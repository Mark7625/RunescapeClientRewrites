// Port of Model.java/ModelHeader.java's data-decode half (real vertex/triangle/texture geometry,
// decoded from the model archive on first request), skeletal-animation deformation half
// (createBones/applyTransformation/transformFrame/mixAnimationFrames, fed by AnimationTable -
// see ANIMATION_TABLE below), the copy constructors (new_merged/new_transformed/new_adjusted),
// and the render half (applyLighting/handleShading, renderAtPoint/renderSingle and their
// method483/method485 clip+depth-sort+rasterise machinery, now including the mouse-picking
// bounding-box precheck and method486/`point_in_triangle` per-triangle fallback, driven live by
// scene.rs's `WorldController::request_2d_trace`/`update_cursor_position` - see those methods'
// own comments) - all real now. `nullLoader`/
// `resetModel` are NOT ported - both are pure memory-pressure-relief calls (logout teardown
// and a lowMemory-mode periodic cache eviction loop, each followed by an explicit System.gc() in
// Java) with no gameplay behavior of their own, and this port's ModelIndexState/RenderScratch
// never accumulate the kind of long-lived static scratch state they'd be relieving anyway - there
// is nothing for either to meaningfully port to.
use std::fs::OpenOptions;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use flate2::read::GzDecoder;

use crate::animation::AnimationTable;
use crate::cache::FileCache;
use crate::cache::buffer::Buffer;
use crate::gfx::DrawingArea;
use crate::rasterizer::Rasterizer;

#[derive(Default, Clone)]
pub struct Model {
    pub model_height: i32,
    pub single_tile: bool,
    // Java's public int[][] triangleSkin/vertexSkin - built by create_bones() from the private
    // 1D triangle_skins/vertex_skins below (which it then clears, matching Java nulling them).
    pub triangle_skin: Option<Vec<Vec<i32>>>,
    pub vertex_skin: Option<Vec<Vec<i32>>>,
    pub an_int_1654: i32,
    pub vertex_count: i32,
    pub vertices_x: Vec<i32>,
    pub vertices_y: Vec<i32>,
    pub vertices_z: Vec<i32>,

    pub triangle_count: i32,
    pub triangle_x: Vec<i32>,
    pub triangle_y: Vec<i32>,
    pub triangle_z: Vec<i32>,
    pub triangle_colours: Vec<i32>,
    pub triangle_draw_type: Option<Vec<i32>>,
    triangle_priorities: Option<Vec<i32>>,
    triangle_priority: i32,
    triangle_alpha: Option<Vec<i32>>,
    triangle_skins: Option<Vec<i32>>,
    vertex_skins: Option<Vec<i32>>,
    // Only ever populated by apply_lighting (still a stub - see its own comment); read by
    // new_adjusted's flag1 branch.
    triangle_hsl_a: Option<Vec<i32>>,
    triangle_hsl_b: Option<Vec<i32>>,
    triangle_hsl_c: Option<Vec<i32>>,
    // Java's `Animable.vertexNormals` (this port doesn't compose Animable into Model - see
    // Animable's own comment - so the field lives here directly instead).
    vertex_normals: Vec<VertexNormal>,
    vertex_normal_offset: Option<Vec<VertexNormal>>,

    pub textured_triangle_count: i32,
    textured_triangle_points_x: Vec<i32>,
    textured_triangle_points_y: Vec<i32>,
    textured_triangle_points_z: Vec<i32>,

    pub max_y: i32,
    pub max_x: i32,
    pub max_z: i32,
    pub min_z: i32,
    pub min_x: i32,
    pub diagonal_2d_above_origin: i32,
    diagonal_3d: i32,
    diagonal_3d_above_origin: i32,
}

impl Model {
    // Port of Model.renderSingle() - projects every vertex through a fixed rotation/translation
    // (no camera frustum, no near-plane clipping - matches Java never checking z>=50 here, unlike
    // render_at_point) and rasterises. Used by interface widgets (the type-6 "3D item preview"
    // panel) that pose a model at a fixed angle rather than a world position.
    #[allow(clippy::too_many_arguments)]
    pub fn render_single(
        &self,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        rotation_y: i32,
        rotation_z: i32,
        rotation_x_w: i32,
        translation_x: i32,
        translation_y: i32,
        translation_z: i32,
    ) {
        let rotation_x = 0; // Java: "was a parameter"
        let centre_x = rasterizer.centre_x;
        let centre_y = rasterizer.centre_y;
        let sine_table = sine_table();
        let cosine_table = cosine_table();
        let sine_x = sine_table[rotation_x as usize];
        let cosine_x = cosine_table[rotation_x as usize];
        let sine_y = sine_table[rotation_y as usize];
        let cosine_y = cosine_table[rotation_y as usize];
        let sine_z = sine_table[rotation_z as usize];
        let cosine_z = cosine_table[rotation_z as usize];
        let sine_x_w = sine_table[rotation_x_w as usize];
        let cosine_x_w = cosine_table[rotation_x_w as usize];
        let camera_depth = translation_y * sine_x_w + translation_z * cosine_x_w >> 16;

        let vertex_count = self.vertex_count as usize;
        let mut scratch = RenderScratch::new(vertex_count);
        for vertex in 0..vertex_count {
            let mut x = self.vertices_x[vertex];
            let mut y = self.vertices_y[vertex];
            let mut z = self.vertices_z[vertex];
            if rotation_z != 0 {
                let new_x = y * sine_z + x * cosine_z >> 16;
                y = y * cosine_z - x * sine_z >> 16;
                x = new_x;
            }
            if rotation_x != 0 {
                let new_y = y * cosine_x - z * sine_x >> 16;
                z = y * sine_x + z * cosine_x >> 16;
                y = new_y;
            }
            if rotation_y != 0 {
                let new_x = z * sine_y + x * cosine_y >> 16;
                z = z * cosine_y - x * sine_y >> 16;
                x = new_x;
            }
            x += translation_x;
            y += translation_y;
            z += translation_z;
            let new_y = y * cosine_x_w - z * sine_x_w >> 16;
            z = y * sine_x_w + z * cosine_x_w >> 16;
            y = new_y;
            scratch.vertex_screen_z[vertex] = z - camera_depth;
            scratch.vertex_screen_x[vertex] = centre_x + (x << 9) / z;
            scratch.vertex_screen_y[vertex] = centre_y + (y << 9) / z;
            if self.textured_triangle_count > 0 {
                scratch.vertex_moved_x[vertex] = x;
                scratch.vertex_moved_y[vertex] = y;
                scratch.vertex_moved_z[vertex] = z;
            }
        }

        self.rasterize_triangles(rasterizer, drawing_area, &scratch, false, false, 0, None);
    }

    // Port of Model.renderAtPoint() - the real projection entry point: transforms every vertex by
    // this model's own rotation (`rotation`, Java's `i`) then the camera's yaw/pitch (the four
    // sine/cosine params) and translation (x/z/y), with the same frustum-culling early-outs Java
    // has (behind the near plane, beyond the far plane, or entirely outside the viewport on any
    // axis) before doing any per-vertex work. `uid` feeds the mouse-picking bounding-box precheck
    // below (`pick`, Java's `aBoolean1684`/`cursorX`/`cursorY` statics, threaded through explicitly
    // instead) - `Some` only when a caller is actually running a mouse-pick pass. Returns the hit
    // `uid` (see `PickRequest`'s own comment on why this is a return value, not an output
    // parameter).
    #[allow(clippy::too_many_arguments)]
    pub fn render_at_point(
        &self,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        rotation: i32,
        y_camera_sine: i32,
        y_camera_cosine: i32,
        x_camera_sine: i32,
        x_camera_cosine: i32,
        x: i32,
        z: i32,
        y: i32,
        uid: i32,
        pick: Option<PickRequest>,
    ) -> Option<i32> {
        let j2 = y * x_camera_cosine - x * x_camera_sine >> 16;
        let k2 = z * y_camera_sine + j2 * y_camera_cosine >> 16;
        let l2 = self.diagonal_2d_above_origin * y_camera_cosine >> 16;
        let i3 = k2 + l2;
        if i3 <= 50 || k2 >= 3500 {
            return None;
        }
        let j3 = y * x_camera_sine + x * x_camera_cosine >> 16;
        let k3 = j3 - self.diagonal_2d_above_origin << 9;
        if k3 / i3 >= drawing_area.viewport_centre_x {
            return None;
        }
        let l3 = j3 + self.diagonal_2d_above_origin << 9;
        if l3 / i3 <= -drawing_area.viewport_centre_x {
            return None;
        }
        let i4 = z * y_camera_cosine - j2 * y_camera_sine >> 16;
        let j4 = self.diagonal_2d_above_origin * y_camera_sine >> 16;
        let k4 = i4 + j4 << 9;
        if k4 / i3 <= -drawing_area.viewport_centre_y {
            return None;
        }
        let l4 = j4 + (self.model_height * y_camera_cosine >> 16);
        let i5 = i4 - l4 << 9;
        if i5 / i3 >= drawing_area.viewport_centre_y {
            return None;
        }
        let j5 = l2 + (self.model_height * y_camera_sine >> 16);
        let mut needs_clip = k2 - j5 <= 50;

        let centre_x = rasterizer.centre_x;
        let centre_y = rasterizer.centre_y;

        // Port of renderAtPoint()'s mouse-pick bounding-box precheck - reuses the frustum-test
        // intermediates above (k2/l2/i3/j3/k3/l3/i4/j4/k4/i5), scaling them into the model's
        // on-screen bounding box; if the cursor falls inside it, either record the hit directly
        // (single_tile objects) or defer to the expensive per-triangle test in
        // rasterize_triangles (anything bigger - the box alone isn't precise enough).
        let mut pick_triangle_test = false;
        let mut pick_hit = None;
        if uid > 0 {
            if let Some(pick) = pick {
                let mut pick_k5 = k2 - l2;
                if pick_k5 <= 50 {
                    pick_k5 = 50;
                }
                let (pick_x_min, pick_x_max) = if j3 > 0 {
                    (k3 / i3, l3 / pick_k5)
                } else {
                    (k3 / pick_k5, l3 / i3)
                };
                let (pick_y_min, pick_y_max) = if i4 > 0 {
                    (i5 / i3, k4 / pick_k5)
                } else {
                    (i5 / pick_k5, k4 / i3)
                };
                let cursor_dx = pick.cursor_x - centre_x;
                let cursor_dy = pick.cursor_y - centre_y;
                if cursor_dx > pick_x_min
                    && cursor_dx < pick_x_max
                    && cursor_dy > pick_y_min
                    && cursor_dy < pick_y_max
                {
                    if self.single_tile {
                        pick_hit = Some(uid);
                    } else {
                        pick_triangle_test = true;
                    }
                }
            }
        }

        let mut sine = 0;
        let mut cosine = 0;
        if rotation != 0 {
            sine = sine_table()[rotation as usize];
            cosine = cosine_table()[rotation as usize];
        }

        let vertex_count = self.vertex_count as usize;
        let mut scratch = RenderScratch::new(vertex_count);
        for vertex in 0..vertex_count {
            let mut x2 = self.vertices_x[vertex];
            let mut y2 = self.vertices_y[vertex];
            let mut z2 = self.vertices_z[vertex];
            if rotation != 0 {
                let new_x2 = z2 * sine + x2 * cosine >> 16;
                z2 = z2 * cosine - x2 * sine >> 16;
                x2 = new_x2;
            }
            x2 += x;
            y2 += z;
            z2 += y;
            let mut translation = z2 * x_camera_sine + x2 * x_camera_cosine >> 16;
            z2 = z2 * x_camera_cosine - x2 * x_camera_sine >> 16;
            x2 = translation;

            translation = y2 * y_camera_cosine - z2 * y_camera_sine >> 16;
            z2 = y2 * y_camera_sine + z2 * y_camera_cosine >> 16;
            y2 = translation;
            scratch.vertex_screen_z[vertex] = z2 - k2;
            if z2 >= 50 {
                scratch.vertex_screen_x[vertex] = centre_x + (x2 << 9) / z2;
                scratch.vertex_screen_y[vertex] = centre_y + (y2 << 9) / z2;
            } else {
                scratch.vertex_screen_x[vertex] = -5000;
                needs_clip = true;
            }
            if needs_clip || self.textured_triangle_count > 0 {
                scratch.vertex_moved_x[vertex] = x2;
                scratch.vertex_moved_y[vertex] = y2;
                scratch.vertex_moved_z[vertex] = z2;
            }
        }

        let triangle_hit = self.rasterize_triangles(
            rasterizer,
            drawing_area,
            &scratch,
            needs_clip,
            pick_triangle_test,
            uid,
            pick,
        );
        pick_hit.or(triangle_hit)
    }

    // Port of Model.method483() - buckets every visible triangle by average screen depth (plus
    // diagonal3DAboveOrigin, matching Java's fixed non-negative bucket-index offset), then paints
    // far-to-near: either straight off each depth bucket (no trianglePriorities), or through the
    // priority-class merge that lets "dynamic" priority 10/11 triangles (ground items, players,
    // ...) interleave with the surrounding static priority classes at the right depth. The two
    // priority-10/11 scratch lists Java keeps as separate fixed arrays (anIntArrayArray1674[10]/
    // [11] + anIntArray1675/1676) collapse into one `priority_triangles`/`priority_depths` pair
    // indexed by priority (10 or 11) here - same data, no separate naming needed.
    #[allow(clippy::too_many_arguments)]
    fn rasterize_triangles(
        &self,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        scratch: &RenderScratch,
        needs_clip: bool,
        mut pick_triangle_test: bool,
        uid: i32,
        pick: Option<PickRequest>,
    ) -> Option<i32> {
        let bucket_count = (self.diagonal_3d.max(0) as usize) + 1;
        let mut buckets: Vec<Vec<i32>> = vec![Vec::new(); bucket_count];
        let mut clip_triangle = vec![false; self.triangle_count as usize];
        let mut restrict_edges = vec![false; self.triangle_count as usize];
        let mut pick_hit = None;

        for triangle in 0..self.triangle_count as usize {
            if self
                .triangle_draw_type
                .as_ref()
                .map(|d| d[triangle] != -1)
                .unwrap_or(true)
            {
                let x = self.triangle_x[triangle] as usize;
                let y = self.triangle_y[triangle] as usize;
                let z = self.triangle_z[triangle] as usize;
                let screen_xx = scratch.vertex_screen_x[x];
                let screen_xy = scratch.vertex_screen_x[y];
                let screen_xz = scratch.vertex_screen_x[z];
                if needs_clip && (screen_xx == -5000 || screen_xy == -5000 || screen_xz == -5000) {
                    clip_triangle[triangle] = true;
                    let depth = (scratch.vertex_screen_z[x]
                        + scratch.vertex_screen_z[y]
                        + scratch.vertex_screen_z[z])
                        / 3
                        + self.diagonal_3d_above_origin;
                    buckets[depth as usize].push(triangle as i32);
                } else {
                    if pick_triangle_test {
                        if let Some(pick) = pick {
                            if point_in_triangle(
                                pick.cursor_x,
                                pick.cursor_y,
                                scratch.vertex_screen_y[x],
                                scratch.vertex_screen_y[y],
                                scratch.vertex_screen_y[z],
                                screen_xx,
                                screen_xy,
                                screen_xz,
                            ) {
                                pick_hit = Some(uid);
                                pick_triangle_test = false;
                            }
                        }
                    }
                    if (screen_xx - screen_xy)
                        * (scratch.vertex_screen_y[z] - scratch.vertex_screen_y[y])
                        - (scratch.vertex_screen_y[x] - scratch.vertex_screen_y[y])
                            * (screen_xz - screen_xy)
                        > 0
                    {
                        clip_triangle[triangle] = false;
                        restrict_edges[triangle] = screen_xx < 0
                            || screen_xy < 0
                            || screen_xz < 0
                            || screen_xx > drawing_area.center_x
                            || screen_xy > drawing_area.center_x
                            || screen_xz > drawing_area.center_x;
                        let depth = (scratch.vertex_screen_z[x]
                            + scratch.vertex_screen_z[y]
                            + scratch.vertex_screen_z[z])
                            / 3
                            + self.diagonal_3d_above_origin;
                        buckets[depth as usize].push(triangle as i32);
                    }
                }
            }
        }

        let Some(priorities) = self.triangle_priorities.as_ref() else {
            for depth in (0..bucket_count).rev() {
                for &triangle in &buckets[depth] {
                    self.rasterise(
                        triangle as usize,
                        rasterizer,
                        drawing_area,
                        scratch,
                        clip_triangle[triangle as usize],
                        restrict_edges[triangle as usize],
                    );
                }
            }
            return pick_hit;
        };

        let mut priority_counts = [0i32; 12];
        let mut priority_depth_sum = [0i32; 12];
        let mut priority_triangles: Vec<Vec<i32>> = vec![Vec::new(); 12];
        let mut priority_depths: Vec<Vec<i32>> = vec![Vec::new(); 12];

        for depth in (0..bucket_count).rev() {
            for &triangle in &buckets[depth] {
                let priority = priorities[triangle as usize] as usize;
                priority_counts[priority] += 1;
                priority_triangles[priority].push(triangle);
                if priority < 10 {
                    priority_depth_sum[priority] += depth as i32;
                } else {
                    priority_depths[priority].push(depth as i32);
                }
            }
        }

        let threshold_1_2 = if priority_counts[1] > 0 || priority_counts[2] > 0 {
            (priority_depth_sum[1] + priority_depth_sum[2])
                / (priority_counts[1] + priority_counts[2])
        } else {
            0
        };
        let threshold_3_4 = if priority_counts[3] > 0 || priority_counts[4] > 0 {
            (priority_depth_sum[3] + priority_depth_sum[4])
                / (priority_counts[3] + priority_counts[4])
        } else {
            0
        };
        let threshold_6_8 = if priority_counts[6] > 0 || priority_counts[8] > 0 {
            (priority_depth_sum[6] + priority_depth_sum[8])
                / (priority_counts[6] + priority_counts[8])
        } else {
            0
        };

        let mut current = 10usize;
        let mut cursor = 0usize;
        let mut remaining = priority_counts[10] as usize;
        if cursor == remaining {
            current = 11;
            remaining = priority_counts[11] as usize;
        }
        let mut head_depth = if cursor < remaining {
            priority_depths[current][cursor]
        } else {
            -1000
        };

        for priority in 0..10usize {
            if priority == 0 {
                while head_depth > threshold_1_2 {
                    head_depth = self.advance_dynamic(
                        rasterizer,
                        drawing_area,
                        scratch,
                        &clip_triangle,
                        &restrict_edges,
                        &priority_triangles,
                        &priority_depths,
                        &priority_counts,
                        &mut current,
                        &mut cursor,
                        &mut remaining,
                    );
                }
            } else if priority == 3 {
                while head_depth > threshold_3_4 {
                    head_depth = self.advance_dynamic(
                        rasterizer,
                        drawing_area,
                        scratch,
                        &clip_triangle,
                        &restrict_edges,
                        &priority_triangles,
                        &priority_depths,
                        &priority_counts,
                        &mut current,
                        &mut cursor,
                        &mut remaining,
                    );
                }
            } else if priority == 5 {
                while head_depth > threshold_6_8 {
                    head_depth = self.advance_dynamic(
                        rasterizer,
                        drawing_area,
                        scratch,
                        &clip_triangle,
                        &restrict_edges,
                        &priority_triangles,
                        &priority_depths,
                        &priority_counts,
                        &mut current,
                        &mut cursor,
                        &mut remaining,
                    );
                }
            }
            for &triangle in &priority_triangles[priority] {
                self.rasterise(
                    triangle as usize,
                    rasterizer,
                    drawing_area,
                    scratch,
                    clip_triangle[triangle as usize],
                    restrict_edges[triangle as usize],
                );
            }
        }

        while head_depth != -1000 {
            head_depth = self.advance_dynamic(
                rasterizer,
                drawing_area,
                scratch,
                &clip_triangle,
                &restrict_edges,
                &priority_triangles,
                &priority_depths,
                &priority_counts,
                &mut current,
                &mut cursor,
                &mut remaining,
            );
        }
        pick_hit
    }

    // Shared "paint the next dynamic-priority (10/11) triangle, then advance the merge cursor"
    // step used by rasterize_triangles' three threshold-drain loops and its final drain-the-rest
    // loop (Java repeats this same block four times rather than factoring it out).
    #[allow(clippy::too_many_arguments)]
    fn advance_dynamic(
        &self,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        scratch: &RenderScratch,
        clip_triangle: &[bool],
        restrict_edges: &[bool],
        priority_triangles: &[Vec<i32>],
        priority_depths: &[Vec<i32>],
        priority_counts: &[i32; 12],
        current: &mut usize,
        cursor: &mut usize,
        remaining: &mut usize,
    ) -> i32 {
        let triangle = priority_triangles[*current][*cursor];
        self.rasterise(
            triangle as usize,
            rasterizer,
            drawing_area,
            scratch,
            clip_triangle[triangle as usize],
            restrict_edges[triangle as usize],
        );
        *cursor += 1;
        if *cursor == *remaining && *current != 11 {
            *current = 11;
            *cursor = 0;
            *remaining = priority_counts[11] as usize;
        }
        if *cursor < *remaining {
            priority_depths[*current][*cursor]
        } else {
            -1000
        }
    }

    // Port of Model.rasterise() - dispatches one triangle to the rasterizer by its low-2-bits
    // draw type (0=gouraud shaded, 1=flat, 2=textured w/ per-vertex colour, 3=textured w/ a
    // single shared colour), or to clip_and_rasterise (method485) if it needs near-plane
    // clipping.
    fn rasterise(
        &self,
        triangle: usize,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        scratch: &RenderScratch,
        needs_clip: bool,
        restrict_edges: bool,
    ) {
        if needs_clip {
            self.clip_and_rasterise(triangle, rasterizer, drawing_area, scratch);
            return;
        }
        let x = self.triangle_x[triangle] as usize;
        let y = self.triangle_y[triangle] as usize;
        let z = self.triangle_z[triangle] as usize;
        rasterizer.restrict_edges = restrict_edges;
        rasterizer.alpha = self
            .triangle_alpha
            .as_ref()
            .map(|a| a[triangle])
            .unwrap_or(0);
        let draw_type = self
            .triangle_draw_type
            .as_ref()
            .map(|d| d[triangle] & 3)
            .unwrap_or(0);
        match draw_type {
            0 => {
                rasterizer.draw_shaded_triangle(
                    drawing_area,
                    scratch.vertex_screen_y[x],
                    scratch.vertex_screen_y[y],
                    scratch.vertex_screen_y[z],
                    scratch.vertex_screen_x[x],
                    scratch.vertex_screen_x[y],
                    scratch.vertex_screen_x[z],
                    self.triangle_hsl_a.as_ref().unwrap()[triangle],
                    self.triangle_hsl_b.as_ref().unwrap()[triangle],
                    self.triangle_hsl_c.as_ref().unwrap()[triangle],
                );
            }
            1 => {
                let colour =
                    rasterizer.hsl_to_rgb[self.triangle_hsl_a.as_ref().unwrap()[triangle] as usize];
                rasterizer.draw_flat_triangle(
                    drawing_area,
                    scratch.vertex_screen_y[x],
                    scratch.vertex_screen_y[y],
                    scratch.vertex_screen_y[z],
                    scratch.vertex_screen_x[x],
                    scratch.vertex_screen_x[y],
                    scratch.vertex_screen_x[z],
                    colour,
                );
            }
            2 | 3 => {
                let tri = (self.triangle_draw_type.as_ref().unwrap()[triangle] >> 2) as usize;
                let x2 = self.textured_triangle_points_x[tri] as usize;
                let y2 = self.textured_triangle_points_y[tri] as usize;
                let z2 = self.textured_triangle_points_z[tri] as usize;
                let texture_id = self.triangle_colours[triangle] as usize;
                rasterizer.ensure_texture_loaded(texture_id);
                let (ca, cb, cc) = if draw_type == 2 {
                    (
                        self.triangle_hsl_a.as_ref().unwrap()[triangle],
                        self.triangle_hsl_b.as_ref().unwrap()[triangle],
                        self.triangle_hsl_c.as_ref().unwrap()[triangle],
                    )
                } else {
                    let a = self.triangle_hsl_a.as_ref().unwrap()[triangle];
                    (a, a, a)
                };
                rasterizer.draw_textured_triangle(
                    drawing_area,
                    scratch.vertex_screen_y[x],
                    scratch.vertex_screen_y[y],
                    scratch.vertex_screen_y[z],
                    scratch.vertex_screen_x[x],
                    scratch.vertex_screen_x[y],
                    scratch.vertex_screen_x[z],
                    ca,
                    cb,
                    cc,
                    scratch.vertex_moved_x[x2],
                    scratch.vertex_moved_x[y2],
                    scratch.vertex_moved_x[z2],
                    scratch.vertex_moved_y[x2],
                    scratch.vertex_moved_y[y2],
                    scratch.vertex_moved_y[z2],
                    scratch.vertex_moved_z[x2],
                    scratch.vertex_moved_z[y2],
                    scratch.vertex_moved_z[z2],
                    texture_id,
                );
            }
            _ => {}
        }
    }

    // Port of Model.method485() - near-plane-clips one triangle by interpolating any vertex
    // behind the near plane (moved_*[vertex] < 50) towards whichever of its two neighbouring
    // vertices are in front of it, using Rasterizer's 0x10000/j reciprocal table
    // (`an_int_array_1469`, Java's modelIntArray4) in place of a per-edge division. Builds up to
    // 4 clipped screen points (3 if no interpolation was needed on that vertex, up to 2 extra if
    // both neighbours needed a clip point) and rasterises the resulting triangle/quad as a fan.
    fn clip_and_rasterise(
        &self,
        triangle: usize,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        scratch: &RenderScratch,
    ) {
        let centre_x = rasterizer.centre_x;
        let centre_y = rasterizer.centre_y;
        let reciprocal = &rasterizer.an_int_array_1469;
        let mut counter = 0usize;
        let mut x_pos = [0i32; 10];
        let mut y_pos = [0i32; 10];
        let mut z_pos = [0i32; 10];

        let x = self.triangle_x[triangle] as usize;
        let y = self.triangle_y[triangle] as usize;
        let z = self.triangle_z[triangle] as usize;
        let moved_x = scratch.vertex_moved_z[x];
        let moved_y = scratch.vertex_moved_z[y];
        let moved_z = scratch.vertex_moved_z[z];
        let hsl_a = self.triangle_hsl_a.as_ref().unwrap();
        let hsl_b = self.triangle_hsl_b.as_ref().unwrap();
        let hsl_c = self.triangle_hsl_c.as_ref().unwrap();

        // Note the explicit inner parens below (`moved_x2 + ((delta * k) >> 16)`, not
        // `(moved_x2 + delta * k) >> 16`) - these aren't redundant grouping, they match real
        // Java parens that deliberately shift just the fixed-point interpolation delta (`k5` etc
        // are 16.16 fixed-point fractions from `reciprocal`) before adding the plain-integer
        // coordinate, not shift the sum of both together.
        if moved_x >= 50 {
            x_pos[counter] = scratch.vertex_screen_x[x];
            y_pos[counter] = scratch.vertex_screen_y[x];
            z_pos[counter] = hsl_a[triangle];
            counter += 1;
        } else {
            let moved_x2 = scratch.vertex_moved_x[x];
            let moved_y2 = scratch.vertex_moved_y[x];
            let colour = hsl_a[triangle];
            if moved_z >= 50 {
                let k5 = (50 - moved_x) * reciprocal[(moved_z - moved_x) as usize];
                x_pos[counter] = centre_x
                    + ((moved_x2 + ((scratch.vertex_moved_x[z] - moved_x2) * k5 >> 16)) << 9) / 50;
                y_pos[counter] = centre_y
                    + ((moved_y2 + ((scratch.vertex_moved_y[z] - moved_y2) * k5 >> 16)) << 9) / 50;
                z_pos[counter] = colour + ((hsl_c[triangle] - colour) * k5 >> 16);
                counter += 1;
            }
            if moved_y >= 50 {
                let l5 = (50 - moved_x) * reciprocal[(moved_y - moved_x) as usize];
                x_pos[counter] = centre_x
                    + ((moved_x2 + ((scratch.vertex_moved_x[y] - moved_x2) * l5 >> 16)) << 9) / 50;
                y_pos[counter] = centre_y
                    + ((moved_y2 + ((scratch.vertex_moved_y[y] - moved_y2) * l5 >> 16)) << 9) / 50;
                z_pos[counter] = colour + ((hsl_b[triangle] - colour) * l5 >> 16);
                counter += 1;
            }
        }
        if moved_y >= 50 {
            x_pos[counter] = scratch.vertex_screen_x[y];
            y_pos[counter] = scratch.vertex_screen_y[y];
            z_pos[counter] = hsl_b[triangle];
            counter += 1;
        } else {
            let moved_x2 = scratch.vertex_moved_x[y];
            let moved_y2 = scratch.vertex_moved_y[y];
            let colour = hsl_b[triangle];
            if moved_x >= 50 {
                let i6 = (50 - moved_y) * reciprocal[(moved_x - moved_y) as usize];
                x_pos[counter] = centre_x
                    + ((moved_x2 + ((scratch.vertex_moved_x[x] - moved_x2) * i6 >> 16)) << 9) / 50;
                y_pos[counter] = centre_y
                    + ((moved_y2 + ((scratch.vertex_moved_y[x] - moved_y2) * i6 >> 16)) << 9) / 50;
                z_pos[counter] = colour + ((hsl_a[triangle] - colour) * i6 >> 16);
                counter += 1;
            }
            if moved_z >= 50 {
                let j6 = (50 - moved_y) * reciprocal[(moved_z - moved_y) as usize];
                x_pos[counter] = centre_x
                    + ((moved_x2 + ((scratch.vertex_moved_x[z] - moved_x2) * j6 >> 16)) << 9) / 50;
                y_pos[counter] = centre_y
                    + ((moved_y2 + ((scratch.vertex_moved_y[z] - moved_y2) * j6 >> 16)) << 9) / 50;
                z_pos[counter] = colour + ((hsl_c[triangle] - colour) * j6 >> 16);
                counter += 1;
            }
        }
        if moved_z >= 50 {
            x_pos[counter] = scratch.vertex_screen_x[z];
            y_pos[counter] = scratch.vertex_screen_y[z];
            z_pos[counter] = hsl_c[triangle];
            counter += 1;
        } else {
            let moved_x2 = scratch.vertex_moved_x[z];
            let moved_y2 = scratch.vertex_moved_y[z];
            let colour = hsl_c[triangle];
            if moved_y >= 50 {
                let k6 = (50 - moved_z) * reciprocal[(moved_y - moved_z) as usize];
                x_pos[counter] = centre_x
                    + ((moved_x2 + ((scratch.vertex_moved_x[y] - moved_x2) * k6 >> 16)) << 9) / 50;
                y_pos[counter] = centre_y
                    + ((moved_y2 + ((scratch.vertex_moved_y[y] - moved_y2) * k6 >> 16)) << 9) / 50;
                z_pos[counter] = colour + ((hsl_b[triangle] - colour) * k6 >> 16);
                counter += 1;
            }
            if moved_x >= 50 {
                let l6 = (50 - moved_z) * reciprocal[(moved_x - moved_z) as usize];
                x_pos[counter] = centre_x
                    + ((moved_x2 + ((scratch.vertex_moved_x[x] - moved_x2) * l6 >> 16)) << 9) / 50;
                y_pos[counter] = centre_y
                    + ((moved_y2 + ((scratch.vertex_moved_y[x] - moved_y2) * l6 >> 16)) << 9) / 50;
                z_pos[counter] = colour + ((hsl_a[triangle] - colour) * l6 >> 16);
                counter += 1;
            }
        }

        let x_a = x_pos[0];
        let x_b = x_pos[1];
        let x_c = x_pos[2];
        let y_a = y_pos[0];
        let y_b = y_pos[1];
        let y_c = y_pos[2];
        if (x_a - x_b) * (y_c - y_b) - (y_a - y_b) * (x_c - x_b) <= 0 {
            return;
        }
        rasterizer.restrict_edges = false;
        let draw_type = self
            .triangle_draw_type
            .as_ref()
            .map(|d| d[triangle] & 3)
            .unwrap_or(0);
        if counter == 3 {
            if x_a < 0
                || x_b < 0
                || x_c < 0
                || x_a > drawing_area.center_x
                || x_b > drawing_area.center_x
                || x_c > drawing_area.center_x
            {
                rasterizer.restrict_edges = true;
            }
            match draw_type {
                0 => rasterizer.draw_shaded_triangle(
                    drawing_area,
                    y_a,
                    y_b,
                    y_c,
                    x_a,
                    x_b,
                    x_c,
                    z_pos[0],
                    z_pos[1],
                    z_pos[2],
                ),
                1 => {
                    let colour = rasterizer.hsl_to_rgb
                        [self.triangle_hsl_a.as_ref().unwrap()[triangle] as usize];
                    rasterizer.draw_flat_triangle(
                        drawing_area,
                        y_a,
                        y_b,
                        y_c,
                        x_a,
                        x_b,
                        x_c,
                        colour,
                    );
                }
                2 | 3 => {
                    let tri = (self.triangle_draw_type.as_ref().unwrap()[triangle] >> 2) as usize;
                    let x2 = self.textured_triangle_points_x[tri] as usize;
                    let y2 = self.textured_triangle_points_y[tri] as usize;
                    let z2 = self.textured_triangle_points_z[tri] as usize;
                    let texture_id = self.triangle_colours[triangle] as usize;
                    rasterizer.ensure_texture_loaded(texture_id);
                    let (ca, cb, cc) = if draw_type == 2 {
                        (z_pos[0], z_pos[1], z_pos[2])
                    } else {
                        let a = self.triangle_hsl_a.as_ref().unwrap()[triangle];
                        (a, a, a)
                    };
                    rasterizer.draw_textured_triangle(
                        drawing_area,
                        y_a,
                        y_b,
                        y_c,
                        x_a,
                        x_b,
                        x_c,
                        ca,
                        cb,
                        cc,
                        scratch.vertex_moved_x[x2],
                        scratch.vertex_moved_x[y2],
                        scratch.vertex_moved_x[z2],
                        scratch.vertex_moved_y[x2],
                        scratch.vertex_moved_y[y2],
                        scratch.vertex_moved_y[z2],
                        scratch.vertex_moved_z[x2],
                        scratch.vertex_moved_z[y2],
                        scratch.vertex_moved_z[z2],
                        texture_id,
                    );
                }
                _ => {}
            }
            return;
        }
        if counter == 4 {
            let x_d = x_pos[3];
            let y_d = y_pos[3];
            if x_a < 0
                || x_b < 0
                || x_c < 0
                || x_a > drawing_area.center_x
                || x_b > drawing_area.center_x
                || x_c > drawing_area.center_x
                || x_d < 0
                || x_d > drawing_area.center_x
            {
                rasterizer.restrict_edges = true;
            }
            match draw_type {
                0 => {
                    rasterizer.draw_shaded_triangle(
                        drawing_area,
                        y_a,
                        y_b,
                        y_c,
                        x_a,
                        x_b,
                        x_c,
                        z_pos[0],
                        z_pos[1],
                        z_pos[2],
                    );
                    rasterizer.draw_shaded_triangle(
                        drawing_area,
                        y_a,
                        y_c,
                        y_d,
                        x_a,
                        x_c,
                        x_d,
                        z_pos[0],
                        z_pos[2],
                        z_pos[3],
                    );
                }
                1 => {
                    let colour = rasterizer.hsl_to_rgb
                        [self.triangle_hsl_a.as_ref().unwrap()[triangle] as usize];
                    rasterizer.draw_flat_triangle(
                        drawing_area,
                        y_a,
                        y_b,
                        y_c,
                        x_a,
                        x_b,
                        x_c,
                        colour,
                    );
                    rasterizer.draw_flat_triangle(
                        drawing_area,
                        y_a,
                        y_c,
                        y_d,
                        x_a,
                        x_c,
                        x_d,
                        colour,
                    );
                }
                2 | 3 => {
                    let tri = (self.triangle_draw_type.as_ref().unwrap()[triangle] >> 2) as usize;
                    let x2 = self.textured_triangle_points_x[tri] as usize;
                    let y2 = self.textured_triangle_points_y[tri] as usize;
                    let z2 = self.textured_triangle_points_z[tri] as usize;
                    let texture_id = self.triangle_colours[triangle] as usize;
                    rasterizer.ensure_texture_loaded(texture_id);
                    let (ca, cb, cc) = if draw_type == 2 {
                        (z_pos[0], z_pos[1], z_pos[2])
                    } else {
                        let a = self.triangle_hsl_a.as_ref().unwrap()[triangle];
                        (a, a, a)
                    };
                    rasterizer.draw_textured_triangle(
                        drawing_area,
                        y_a,
                        y_b,
                        y_c,
                        x_a,
                        x_b,
                        x_c,
                        ca,
                        cb,
                        cc,
                        scratch.vertex_moved_x[x2],
                        scratch.vertex_moved_x[y2],
                        scratch.vertex_moved_x[z2],
                        scratch.vertex_moved_y[x2],
                        scratch.vertex_moved_y[y2],
                        scratch.vertex_moved_y[z2],
                        scratch.vertex_moved_z[x2],
                        scratch.vertex_moved_z[y2],
                        scratch.vertex_moved_z[z2],
                        texture_id,
                    );
                    let (ca2, cb2, cc2) = if draw_type == 2 {
                        (z_pos[0], z_pos[2], z_pos[3])
                    } else {
                        (ca, cb, cc)
                    };
                    rasterizer.draw_textured_triangle(
                        drawing_area,
                        y_a,
                        y_c,
                        y_d,
                        x_a,
                        x_c,
                        x_d,
                        ca2,
                        cb2,
                        cc2,
                        scratch.vertex_moved_x[x2],
                        scratch.vertex_moved_x[y2],
                        scratch.vertex_moved_x[z2],
                        scratch.vertex_moved_y[x2],
                        scratch.vertex_moved_y[y2],
                        scratch.vertex_moved_y[z2],
                        scratch.vertex_moved_z[x2],
                        scratch.vertex_moved_z[y2],
                        scratch.vertex_moved_z[z2],
                        texture_id,
                    );
                }
                _ => {}
            }
        }
    }

    // Port of Model.getModel()/isCached() - real now: decodes from the local model archive
    // (idx1) the first time either is called for a given id, caching the header (not the
    // decoded Model itself - matching Java, which always reconstructs a fresh Model from the
    // cached header's raw bytes on every getModel() call). See `init`'s doc comment for the one
    // deliberate behavioral difference (synchronous instead of Java's async on-demand fetch).
    pub fn get_model(id: i32) -> Option<Model> {
        let index = MODEL_INDEX.get()?;
        let mut state = index.lock().unwrap();
        if !state.ensure_header(id) {
            return None;
        }
        let header = state.headers[id as usize].as_ref().unwrap();
        Some(Model::decode(header))
    }

    pub fn is_cached(id: i32) -> bool {
        let Some(index) = MODEL_INDEX.get() else {
            return false;
        };
        let mut state = index.lock().unwrap();
        state.ensure_header(id)
    }

    // Port of the private `Model(int model)` decode constructor - unpacks one model's vertices,
    // triangle vertex indices, colours, and per-triangle texture/priority/alpha/skin data from
    // its raw archive bytes, using the byte-offset table ModelHeader::load already computed.
    fn decode(header: &ModelHeader) -> Model {
        let data: &[u8] = &header.model_data;
        let vertex_count = header.vertex_count;
        let triangle_count = header.triangle_count;
        let textured_triangle_count = header.textured_triangle_count;

        let mut vertices_x = vec![0i32; vertex_count as usize];
        let mut vertices_y = vec![0i32; vertex_count as usize];
        let mut vertices_z = vec![0i32; vertex_count as usize];
        let mut vertex_skins =
            (header.vertex_skin_offset >= 0).then(|| vec![0i32; vertex_count as usize]);

        let mut direction_stream = Buffer::new(data);
        direction_stream.position = header.vertex_direction_offset as usize;
        let mut x_stream = Buffer::new(data);
        x_stream.position = header.data_offset_x as usize;
        let mut y_stream = Buffer::new(data);
        y_stream.position = header.data_offset_y as usize;
        let mut z_stream = Buffer::new(data);
        z_stream.position = header.data_offset_z as usize;
        let mut vertex_skin_stream = Buffer::new(data);
        if header.vertex_skin_offset >= 0 {
            vertex_skin_stream.position = header.vertex_skin_offset as usize;
        }

        let mut base_x = 0;
        let mut base_y = 0;
        let mut base_z = 0;
        for vertex in 0..vertex_count as usize {
            let flag = direction_stream.get_unsigned_byte();
            let mut current_x = 0;
            if (flag & 1) != 0 {
                current_x = x_stream.get_smart_a();
            }
            let mut current_y = 0;
            if (flag & 2) != 0 {
                current_y = y_stream.get_smart_a();
            }
            let mut current_z = 0;
            if (flag & 4) != 0 {
                current_z = z_stream.get_smart_a();
            }
            vertices_x[vertex] = base_x + current_x;
            vertices_y[vertex] = base_y + current_y;
            vertices_z[vertex] = base_z + current_z;
            base_x = vertices_x[vertex];
            base_y = vertices_y[vertex];
            base_z = vertices_z[vertex];
            if let Some(skins) = &mut vertex_skins {
                skins[vertex] = vertex_skin_stream.get_unsigned_byte();
            }
        }

        let mut triangle_colours = vec![0i32; triangle_count as usize];
        let mut triangle_draw_type =
            (header.texture_pointer_offset >= 0).then(|| vec![0i32; triangle_count as usize]);
        let mut triangle_priorities =
            (header.triangle_priority_offset >= 0).then(|| vec![0i32; triangle_count as usize]);
        let triangle_priority = if header.triangle_priority_offset >= 0 {
            0
        } else {
            -header.triangle_priority_offset - 1
        };
        let mut triangle_alpha =
            (header.triangle_alpha_offset >= 0).then(|| vec![0i32; triangle_count as usize]);
        let mut triangle_skins =
            (header.triangle_skin_offset >= 0).then(|| vec![0i32; triangle_count as usize]);

        let mut colour_stream = Buffer::new(data);
        colour_stream.position = header.colour_data_offset as usize;
        let mut texture_pointer_stream = Buffer::new(data);
        if header.texture_pointer_offset >= 0 {
            texture_pointer_stream.position = header.texture_pointer_offset as usize;
        }
        let mut priority_stream = Buffer::new(data);
        if header.triangle_priority_offset >= 0 {
            priority_stream.position = header.triangle_priority_offset as usize;
        }
        let mut alpha_stream = Buffer::new(data);
        if header.triangle_alpha_offset >= 0 {
            alpha_stream.position = header.triangle_alpha_offset as usize;
        }
        let mut triangle_skin_stream = Buffer::new(data);
        if header.triangle_skin_offset >= 0 {
            triangle_skin_stream.position = header.triangle_skin_offset as usize;
        }

        for triangle in 0..triangle_count as usize {
            triangle_colours[triangle] = colour_stream.get_unsigned_le_short();
            if let Some(draw_type) = &mut triangle_draw_type {
                draw_type[triangle] = texture_pointer_stream.get_unsigned_byte();
            }
            if let Some(priorities) = &mut triangle_priorities {
                priorities[triangle] = priority_stream.get_unsigned_byte();
            }
            if let Some(alpha) = &mut triangle_alpha {
                alpha[triangle] = alpha_stream.get_unsigned_byte();
            }
            if let Some(skins) = &mut triangle_skins {
                skins[triangle] = triangle_skin_stream.get_unsigned_byte();
            }
        }

        let mut triangle_x = vec![0i32; triangle_count as usize];
        let mut triangle_y = vec![0i32; triangle_count as usize];
        let mut triangle_z = vec![0i32; triangle_count as usize];

        let mut triangle_data_stream = Buffer::new(data);
        triangle_data_stream.position = header.triangle_data_offset as usize;
        let mut triangle_type_stream = Buffer::new(data);
        triangle_type_stream.position = header.triangle_type_offset as usize;

        let mut point_x = 0;
        let mut point_y = 0;
        let mut point_z = 0;
        let mut running_offset = 0;
        for triangle in 0..triangle_count as usize {
            let point_type = triangle_type_stream.get_unsigned_byte();
            if point_type == 1 {
                point_x = triangle_data_stream.get_smart_a() + running_offset;
                running_offset = point_x;
                point_y = triangle_data_stream.get_smart_a() + running_offset;
                running_offset = point_y;
                point_z = triangle_data_stream.get_smart_a() + running_offset;
                running_offset = point_z;
            } else if point_type == 2 {
                point_y = point_z;
                point_z = triangle_data_stream.get_smart_a() + running_offset;
                running_offset = point_z;
            } else if point_type == 3 {
                point_x = point_z;
                point_z = triangle_data_stream.get_smart_a() + running_offset;
                running_offset = point_z;
            } else if point_type == 4 {
                let old_point_x = point_x;
                point_x = point_y;
                point_y = old_point_x;
                point_z = triangle_data_stream.get_smart_a() + running_offset;
                running_offset = point_z;
            }
            triangle_x[triangle] = point_x;
            triangle_y[triangle] = point_y;
            triangle_z[triangle] = point_z;
        }

        let mut textured_triangle_points_x = vec![0i32; textured_triangle_count as usize];
        let mut textured_triangle_points_y = vec![0i32; textured_triangle_count as usize];
        let mut textured_triangle_points_z = vec![0i32; textured_triangle_count as usize];
        let mut textured_triangle_stream = Buffer::new(data);
        textured_triangle_stream.position = header.textured_triangle_offset as usize;
        for triangle in 0..textured_triangle_count as usize {
            textured_triangle_points_x[triangle] = textured_triangle_stream.get_unsigned_le_short();
            textured_triangle_points_y[triangle] = textured_triangle_stream.get_unsigned_le_short();
            textured_triangle_points_z[triangle] = textured_triangle_stream.get_unsigned_le_short();
        }

        Model {
            single_tile: false,
            vertex_count,
            vertices_x,
            vertices_y,
            vertices_z,
            triangle_count,
            triangle_x,
            triangle_y,
            triangle_z,
            triangle_colours,
            triangle_draw_type,
            triangle_priorities,
            triangle_priority,
            triangle_alpha,
            triangle_skins,
            vertex_skins,
            textured_triangle_count,
            textured_triangle_points_x,
            textured_triangle_points_y,
            textured_triangle_points_z,
            ..Default::default()
        }
    }

    // Port of Model.calculateDiagonals() - pure bounding/height computation from vertex data, no
    // rendering dependency. Not called automatically by decode() (Java's own decode constructor
    // doesn't call it either - only the multi-submodel merge constructor does, which isn't
    // ported yet); callers that need real model_height/diagonal2DAboveOrigin call this explicitly.
    pub fn calculate_diagonals(&mut self) {
        self.model_height = 0;
        self.diagonal_2d_above_origin = 0;
        self.max_y = 0;
        for vertex in 0..self.vertex_count as usize {
            let x = self.vertices_x[vertex];
            let y = self.vertices_y[vertex];
            let z = self.vertices_z[vertex];
            if -y > self.model_height {
                self.model_height = -y;
            }
            if y > self.max_y {
                self.max_y = y;
            }
            let bounds = x * x + z * z;
            if bounds > self.diagonal_2d_above_origin {
                self.diagonal_2d_above_origin = bounds;
            }
        }
        self.diagonal_2d_above_origin =
            ((self.diagonal_2d_above_origin as f64).sqrt() + 0.99) as i32;
        self.diagonal_3d_above_origin =
            (((self.diagonal_2d_above_origin * self.diagonal_2d_above_origin
                + self.model_height * self.model_height) as f64)
                .sqrt()
                + 0.99) as i32;
        self.diagonal_3d = self.diagonal_3d_above_origin
            + (((self.diagonal_2d_above_origin * self.diagonal_2d_above_origin
                + self.max_y * self.max_y) as f64)
                .sqrt()
                + 0.99) as i32;
    }

    // Port of Model's multi-submodel merge constructor (`new Model(modelCount, models)`) - merges
    // every non-null entry of `models` into one Model, deduplicating shared vertices via
    // get_first_identical_vertex_id. Callers build the same "array with possibly-missing entries"
    // shape Java does (pushing whatever Model::get_model returned, null or not) and hand it here;
    // `modelCount` isn't a separate parameter since every existing caller's slice is already
    // exactly that length.
    //
    // Matches a real Java quirk: vertices_x/y/z (and vertex_skins) are allocated at the
    // pre-dedup capacity (sum of every input model's vertex_count) but only filled up to the
    // post-dedup vertex_count, same as Java's own oversized `new int[this.vertexCount]` (read
    // before being reset to 0 and recounted). Unlike Model::decode()'s output, this Model's
    // vertices_x.len() is NOT vertex_count - callers must bound by vertex_count, not .len().
    pub fn new_merged(models: &[Option<Model>]) -> Model {
        let mut set_draw_type = false;
        let mut set_priority = false;
        let mut set_alpha = false;
        let mut set_skins = false;
        let mut vertex_count = 0;
        let mut triangle_count = 0;
        let mut textured_triangle_count = 0;
        let mut triangle_priority = -1;
        for model in models.iter().flatten() {
            vertex_count += model.vertex_count;
            triangle_count += model.triangle_count;
            textured_triangle_count += model.textured_triangle_count;
            set_draw_type |= model.triangle_draw_type.is_some();
            if model.triangle_priorities.is_some() {
                set_priority = true;
            } else {
                if triangle_priority == -1 {
                    triangle_priority = model.triangle_priority;
                }
                if triangle_priority != model.triangle_priority {
                    set_priority = true;
                }
            }
            set_alpha |= model.triangle_alpha.is_some();
            set_skins |= model.triangle_skins.is_some();
        }

        let mut result = Model {
            single_tile: false,
            vertices_x: vec![0; vertex_count as usize],
            vertices_y: vec![0; vertex_count as usize],
            vertices_z: vec![0; vertex_count as usize],
            vertex_skins: Some(vec![0; vertex_count as usize]),
            triangle_x: vec![0; triangle_count as usize],
            triangle_y: vec![0; triangle_count as usize],
            triangle_z: vec![0; triangle_count as usize],
            textured_triangle_points_x: vec![0; textured_triangle_count as usize],
            textured_triangle_points_y: vec![0; textured_triangle_count as usize],
            textured_triangle_points_z: vec![0; textured_triangle_count as usize],
            triangle_draw_type: set_draw_type.then(|| vec![0; triangle_count as usize]),
            triangle_priorities: set_priority.then(|| vec![0; triangle_count as usize]),
            triangle_alpha: set_alpha.then(|| vec![0; triangle_count as usize]),
            triangle_skins: set_skins.then(|| vec![0; triangle_count as usize]),
            triangle_colours: vec![0; triangle_count as usize],
            triangle_priority,
            vertex_count: 0,
            triangle_count: 0,
            textured_triangle_count: 0,
            ..Default::default()
        };

        let mut count = 0;
        for model in models.iter().flatten() {
            for triangle in 0..model.triangle_count as usize {
                let index = result.triangle_count as usize;
                if let Some(draw_type) = result.triangle_draw_type.as_mut() {
                    draw_type[index] = match &model.triangle_draw_type {
                        None => 0,
                        Some(source) => {
                            let mut value = source[triangle];
                            if value & 2 == 2 {
                                value += count << 2;
                            }
                            value
                        }
                    };
                }
                if let Some(priorities) = result.triangle_priorities.as_mut() {
                    priorities[index] = match &model.triangle_priorities {
                        None => model.triangle_priority,
                        Some(source) => source[triangle],
                    };
                }
                if let Some(alpha) = result.triangle_alpha.as_mut() {
                    alpha[index] = match &model.triangle_alpha {
                        None => 0,
                        Some(source) => source[triangle],
                    };
                }
                if let (Some(skins), Some(source)) =
                    (result.triangle_skins.as_mut(), &model.triangle_skins)
                {
                    skins[index] = source[triangle];
                }
                result.triangle_colours[index] = model.triangle_colours[triangle];
                result.triangle_x[index] =
                    result.get_first_identical_vertex_id(model, model.triangle_x[triangle]);
                result.triangle_y[index] =
                    result.get_first_identical_vertex_id(model, model.triangle_y[triangle]);
                result.triangle_z[index] =
                    result.get_first_identical_vertex_id(model, model.triangle_z[triangle]);
                result.triangle_count += 1;
            }

            for triangle in 0..model.textured_triangle_count as usize {
                let index = result.textured_triangle_count as usize;
                result.textured_triangle_points_x[index] = result.get_first_identical_vertex_id(
                    model,
                    model.textured_triangle_points_x[triangle],
                );
                result.textured_triangle_points_y[index] = result.get_first_identical_vertex_id(
                    model,
                    model.textured_triangle_points_y[triangle],
                );
                result.textured_triangle_points_z[index] = result.get_first_identical_vertex_id(
                    model,
                    model.textured_triangle_points_z[triangle],
                );
                result.textured_triangle_count += 1;
            }

            count += model.textured_triangle_count;
        }

        result
    }

    // Port of Model's 2-submodel appearance-overlay merge constructor (`new Model(Model[]
    // models)` - modelCount hardcoded to 2 in Java, "was parameter"). Used for attaching a
    // spot-animation graphic or a server-forced modified-appearance model onto an already-lit
    // base model (net/npc.rs, net/player.rs) - unlike new_merged (`new Model(int, Model[])`'s
    // vertex-dedup variant used for equipment/body-part merging), this one concatenates vertices
    // directly (no dedup) and copies the already-resolved triangle_hsl_a/b/c straight across,
    // assuming every sub-model already went through apply_lighting/handle_shading. Critically, it
    // also calls calculate_diagonals() itself at the end - unlike new_merged's callers (which all
    // recompute diagonals downstream some other way), nothing else does for this variant, and
    // skipping it left diagonal_3d/diagonal_3d_above_origin at their zero default, which
    // rasterize_triangles's depth-bucket indexing assumes is always a real bound.
    pub fn new_combined(models: &[Option<Model>]) -> Model {
        let mut set_draw_type = false;
        let mut set_priority = false;
        let mut set_alpha = false;
        let mut vertex_count = 0;
        let mut triangle_count = 0;
        let mut textured_triangle_count = 0;
        let mut triangle_priority = -1;
        for model in models.iter().flatten() {
            vertex_count += model.vertex_count;
            triangle_count += model.triangle_count;
            textured_triangle_count += model.textured_triangle_count;
            set_draw_type |= model.triangle_draw_type.is_some();
            if model.triangle_priorities.is_some() {
                set_priority = true;
            } else {
                if triangle_priority == -1 {
                    triangle_priority = model.triangle_priority;
                }
                if triangle_priority != model.triangle_priority {
                    set_priority = true;
                }
            }
            set_alpha |= model.triangle_alpha.is_some();
        }

        let mut result = Model {
            single_tile: false,
            vertices_x: vec![0; vertex_count as usize],
            vertices_y: vec![0; vertex_count as usize],
            vertices_z: vec![0; vertex_count as usize],
            triangle_x: vec![0; triangle_count as usize],
            triangle_y: vec![0; triangle_count as usize],
            triangle_z: vec![0; triangle_count as usize],
            triangle_hsl_a: Some(vec![0; triangle_count as usize]),
            triangle_hsl_b: Some(vec![0; triangle_count as usize]),
            triangle_hsl_c: Some(vec![0; triangle_count as usize]),
            textured_triangle_points_x: vec![0; textured_triangle_count as usize],
            textured_triangle_points_y: vec![0; textured_triangle_count as usize],
            textured_triangle_points_z: vec![0; textured_triangle_count as usize],
            triangle_draw_type: set_draw_type.then(|| vec![0; triangle_count as usize]),
            triangle_priorities: set_priority.then(|| vec![0; triangle_count as usize]),
            triangle_alpha: set_alpha.then(|| vec![0; triangle_count as usize]),
            triangle_colours: vec![0; triangle_count as usize],
            triangle_priority,
            vertex_count: 0,
            triangle_count: 0,
            textured_triangle_count: 0,
            ..Default::default()
        };

        let mut count = 0;
        for model in models.iter().flatten() {
            let v = result.vertex_count;
            for vertex in 0..model.vertex_count as usize {
                let index = result.vertex_count as usize;
                result.vertices_x[index] = model.vertices_x[vertex];
                result.vertices_y[index] = model.vertices_y[vertex];
                result.vertices_z[index] = model.vertices_z[vertex];
                result.vertex_count += 1;
            }

            for triangle in 0..model.triangle_count as usize {
                let index = result.triangle_count as usize;
                result.triangle_x[index] = model.triangle_x[triangle] + v;
                result.triangle_y[index] = model.triangle_y[triangle] + v;
                result.triangle_z[index] = model.triangle_z[triangle] + v;
                result.triangle_hsl_a.as_mut().unwrap()[index] =
                    model.triangle_hsl_a.as_ref().unwrap()[triangle];
                result.triangle_hsl_b.as_mut().unwrap()[index] =
                    model.triangle_hsl_b.as_ref().unwrap()[triangle];
                result.triangle_hsl_c.as_mut().unwrap()[index] =
                    model.triangle_hsl_c.as_ref().unwrap()[triangle];
                if let Some(draw_type) = result.triangle_draw_type.as_mut() {
                    draw_type[index] = match &model.triangle_draw_type {
                        None => 0,
                        Some(source) => {
                            let mut value = source[triangle];
                            if value & 2 == 2 {
                                value += count << 2;
                            }
                            value
                        }
                    };
                }
                if let Some(priorities) = result.triangle_priorities.as_mut() {
                    priorities[index] = match &model.triangle_priorities {
                        None => model.triangle_priority,
                        Some(source) => source[triangle],
                    };
                }
                if let Some(alpha) = result.triangle_alpha.as_mut() {
                    alpha[index] = match &model.triangle_alpha {
                        None => 0,
                        Some(source) => source[triangle],
                    };
                }
                result.triangle_colours[index] = model.triangle_colours[triangle];
                result.triangle_count += 1;
            }

            for triangle in 0..model.textured_triangle_count as usize {
                let index = result.textured_triangle_count as usize;
                result.textured_triangle_points_x[index] =
                    model.textured_triangle_points_x[triangle] + v;
                result.textured_triangle_points_y[index] =
                    model.textured_triangle_points_y[triangle] + v;
                result.textured_triangle_points_z[index] =
                    model.textured_triangle_points_z[triangle] + v;
                result.textured_triangle_count += 1;
            }

            count += model.textured_triangle_count;
        }

        result.calculate_diagonals();
        result
    }

    // Port of Model.getFirstIdenticalVertexId() - new_merged's vertex-dedup helper: finds an
    // already-written vertex in `self` with the same x/y/z as `model`'s `vertex`th vertex, or
    // appends a new one (carrying its skin id along, if any) and returns that index instead.
    fn get_first_identical_vertex_id(&mut self, model: &Model, vertex: i32) -> i32 {
        let vertex = vertex as usize;
        let x = model.vertices_x[vertex];
        let y = model.vertices_y[vertex];
        let z = model.vertices_z[vertex];
        let mut vertex_id = -1;
        for v in 0..self.vertex_count as usize {
            if x != self.vertices_x[v] || y != self.vertices_y[v] || z != self.vertices_z[v] {
                continue;
            }
            vertex_id = v as i32;
            break;
        }

        if vertex_id == -1 {
            let index = self.vertex_count as usize;
            self.vertices_x[index] = x;
            self.vertices_y[index] = y;
            self.vertices_z[index] = z;
            if let (Some(skins), Some(source)) = (self.vertex_skins.as_mut(), &model.vertex_skins) {
                skins[index] = source[vertex];
            }
            vertex_id = self.vertex_count;
            self.vertex_count += 1;
        }
        vertex_id
    }

    // Port of `Model(boolean flag, boolean flag1, boolean flag2, Model model)` - wraps an
    // existing model, optionally re-zeroing triangleAlpha where the source had none. `flag` and
    // `flag2` (Java's "share the array reference" vs. "arraycopy a fresh one" choice for
    // triangleColours/vertices) produce identical *content* either way under Rust's ownership
    // model (an arraycopy over exactly vertex_count/triangle_count elements of a Vec that's
    // already exactly that long clones the same values a shared reference would read) - so both
    // are always cloned, matching the deliberate simplification used throughout this port's copy
    // constructors.
    pub fn new_transformed(_flag: bool, flag1: bool, _flag2: bool, model: &Model) -> Model {
        let triangle_alpha = if flag1 {
            model.triangle_alpha.clone()
        } else {
            Some(match &model.triangle_alpha {
                None => vec![0; model.triangle_count as usize],
                Some(source) => source.clone(),
            })
        };

        Model {
            single_tile: false,
            vertex_count: model.vertex_count,
            triangle_count: model.triangle_count,
            textured_triangle_count: model.textured_triangle_count,
            vertices_x: model.vertices_x.clone(),
            vertices_y: model.vertices_y.clone(),
            vertices_z: model.vertices_z.clone(),
            triangle_colours: model.triangle_colours.clone(),
            triangle_alpha,
            vertex_skins: model.vertex_skins.clone(),
            triangle_skins: model.triangle_skins.clone(),
            triangle_draw_type: model.triangle_draw_type.clone(),
            triangle_x: model.triangle_x.clone(),
            triangle_y: model.triangle_y.clone(),
            triangle_z: model.triangle_z.clone(),
            triangle_priorities: model.triangle_priorities.clone(),
            triangle_priority: model.triangle_priority,
            textured_triangle_points_x: model.textured_triangle_points_x.clone(),
            textured_triangle_points_y: model.textured_triangle_points_y.clone(),
            textured_triangle_points_z: model.textured_triangle_points_z.clone(),
            ..Default::default()
        }
    }

    // Port of `Model(boolean flag, boolean flag1, Model model)` - `flag` is content-irrelevant
    // for the same reason given on new_transformed above (verticesY is always cloned in full).
    // `flag1` re-derives triangleHSLA/B/C + triangleDrawType + vertexNormals from the source
    // instead of sharing them, which only matters once something populates them (apply_lighting -
    // still a stub, see its own comment). Until then, a flag1=true source has no real lighting
    // data to copy; this treats that as "nothing to copy" (zero-filled/empty) rather than
    // replicate the NPE Java would equally hit reading those same unset fields.
    pub fn new_adjusted(flag: bool, flag1: bool, model: &Model) -> Model {
        let _ = flag;
        let (
            triangle_hsl_a,
            triangle_hsl_b,
            triangle_hsl_c,
            triangle_draw_type,
            vertex_normals,
            vertex_normal_offset,
        ) = if flag1 {
            let triangle_hsl_a = Some(match &model.triangle_hsl_a {
                Some(source) => source.clone(),
                None => vec![0; model.triangle_count as usize],
            });
            let triangle_hsl_b = Some(match &model.triangle_hsl_b {
                Some(source) => source.clone(),
                None => vec![0; model.triangle_count as usize],
            });
            let triangle_hsl_c = Some(match &model.triangle_hsl_c {
                Some(source) => source.clone(),
                None => vec![0; model.triangle_count as usize],
            });
            let triangle_draw_type = Some(match &model.triangle_draw_type {
                Some(source) => source.clone(),
                None => vec![0; model.triangle_count as usize],
            });
            let vertex_normals = if model.vertex_normals.len() == model.vertex_count as usize {
                model.vertex_normals.clone()
            } else {
                vec![VertexNormal::default(); model.vertex_count as usize]
            };
            (
                triangle_hsl_a,
                triangle_hsl_b,
                triangle_hsl_c,
                triangle_draw_type,
                vertex_normals,
                model.vertex_normal_offset.clone(),
            )
        } else {
            (
                model.triangle_hsl_a.clone(),
                model.triangle_hsl_b.clone(),
                model.triangle_hsl_c.clone(),
                model.triangle_draw_type.clone(),
                Vec::new(),
                None,
            )
        };

        Model {
            single_tile: false,
            vertex_count: model.vertex_count,
            triangle_count: model.triangle_count,
            textured_triangle_count: model.textured_triangle_count,
            vertices_x: model.vertices_x.clone(),
            vertices_y: model.vertices_y.clone(),
            vertices_z: model.vertices_z.clone(),
            triangle_colours: model.triangle_colours.clone(),
            triangle_alpha: model.triangle_alpha.clone(),
            triangle_priorities: model.triangle_priorities.clone(),
            triangle_priority: model.triangle_priority,
            triangle_x: model.triangle_x.clone(),
            triangle_y: model.triangle_y.clone(),
            triangle_z: model.triangle_z.clone(),
            textured_triangle_points_x: model.textured_triangle_points_x.clone(),
            textured_triangle_points_y: model.textured_triangle_points_y.clone(),
            textured_triangle_points_z: model.textured_triangle_points_z.clone(),
            triangle_hsl_a,
            triangle_hsl_b,
            triangle_hsl_c,
            triangle_draw_type,
            vertex_normals,
            vertex_normal_offset,
            model_height: model.model_height,
            max_y: model.max_y,
            diagonal_2d_above_origin: model.diagonal_2d_above_origin,
            diagonal_3d_above_origin: model.diagonal_3d_above_origin,
            diagonal_3d: model.diagonal_3d,
            min_x: model.min_x,
            max_z: model.max_z,
            min_z: model.min_z,
            max_x: model.max_x,
            ..Default::default()
        }
    }

    pub fn mirror(&mut self) {
        for vertex in 0..self.vertex_count as usize {
            self.vertices_z[vertex] = -self.vertices_z[vertex];
        }
        for triangle in 0..self.triangle_count as usize {
            let x = self.triangle_x[triangle];
            self.triangle_x[triangle] = self.triangle_z[triangle];
            self.triangle_z[triangle] = x;
        }
    }

    pub fn recolour(&mut self, target_colour: i32, replacement_colour: i32) {
        for triangle in 0..self.triangle_count as usize {
            if self.triangle_colours[triangle] == target_colour {
                self.triangle_colours[triangle] = replacement_colour;
            }
        }
    }

    pub fn translate(&mut self, x: i32, y: i32, z: i32) {
        for vertex in 0..self.vertex_count as usize {
            self.vertices_x[vertex] += x;
            self.vertices_y[vertex] += y;
            self.vertices_z[vertex] += z;
        }
    }

    pub fn scale_t(&mut self, x: i32, z: i32, y: i32) {
        for vertex in 0..self.vertex_count as usize {
            self.vertices_x[vertex] = (self.vertices_x[vertex] * x) / 128;
            self.vertices_y[vertex] = (self.vertices_y[vertex] * y) / 128;
            self.vertices_z[vertex] = (self.vertices_z[vertex] * z) / 128;
        }
    }

    // Port of Model.applyLighting() - computes a face normal per triangle, then either
    // accumulates it into each of the triangle's 3 vertices' running VertexNormal (for
    // handleShading's later per-vertex Gouraud lookup, when flatShading is false and the
    // triangle isn't itself flagged flat-shaded) or resolves a single flat-shaded triangleHSLA
    // value right here. `light_mod`/`magnitude_multiplier` are Java's lightMod/
    // magnitudeMultiplier (ambient level and contrast, despite the generic names - matches every
    // existing caller passing `64 + ambient, 850/768 + contrast, ...`).
    pub fn apply_lighting(
        &mut self,
        light_mod: i32,
        magnitude_multiplier: i32,
        light_x: i32,
        light_y: i32,
        light_z: i32,
        flat_shading: bool,
    ) {
        let light_magnitude =
            ((light_x * light_x + light_y * light_y + light_z * light_z) as f64).sqrt() as i32;
        let magnitude = magnitude_multiplier * light_magnitude >> 8;
        if self.triangle_hsl_a.is_none() {
            self.triangle_hsl_a = Some(vec![0; self.triangle_count as usize]);
            self.triangle_hsl_b = Some(vec![0; self.triangle_count as usize]);
            self.triangle_hsl_c = Some(vec![0; self.triangle_count as usize]);
        }
        if self.vertex_normals.len() != self.vertex_count as usize {
            self.vertex_normals = vec![VertexNormal::default(); self.vertex_count as usize];
        }
        for triangle in 0..self.triangle_count as usize {
            let tri_x = self.triangle_x[triangle] as usize;
            let tri_y = self.triangle_y[triangle] as usize;
            let tri_z = self.triangle_z[triangle] as usize;
            let distance_x_xy = self.vertices_x[tri_y] - self.vertices_x[tri_x];
            let distance_y_xy = self.vertices_y[tri_y] - self.vertices_y[tri_x];
            let distance_z_xy = self.vertices_z[tri_y] - self.vertices_z[tri_x];
            let distance_x_zx = self.vertices_x[tri_z] - self.vertices_x[tri_x];
            let distance_y_zx = self.vertices_y[tri_z] - self.vertices_y[tri_x];
            let distance_z_zx = self.vertices_z[tri_z] - self.vertices_z[tri_x];
            let mut normal_x = distance_y_xy * distance_z_zx - distance_y_zx * distance_z_xy;
            let mut normal_y = distance_z_xy * distance_x_zx - distance_z_zx * distance_x_xy;
            let mut normal_z = distance_x_xy * distance_y_zx - distance_x_zx * distance_y_xy;
            while normal_x > 8192
                || normal_y > 8192
                || normal_z > 8192
                || normal_x < -8192
                || normal_y < -8192
                || normal_z < -8192
            {
                normal_x >>= 1;
                normal_y >>= 1;
                normal_z >>= 1;
            }
            let mut normal_length =
                ((normal_x * normal_x + normal_y * normal_y + normal_z * normal_z) as f64).sqrt()
                    as i32;
            if normal_length <= 0 {
                normal_length = 1;
            }
            normal_x = (normal_x * 256) / normal_length;
            normal_y = (normal_y * 256) / normal_length;
            normal_z = (normal_z * 256) / normal_length;
            let shared = self
                .triangle_draw_type
                .as_ref()
                .map(|d| d[triangle] & 1 == 0)
                .unwrap_or(true);
            if shared {
                let vn = &mut self.vertex_normals[tri_x];
                vn.x += normal_x;
                vn.y += normal_y;
                vn.z += normal_z;
                vn.magnitude += 1;
                let vn = &mut self.vertex_normals[tri_y];
                vn.x += normal_x;
                vn.y += normal_y;
                vn.z += normal_z;
                vn.magnitude += 1;
                let vn = &mut self.vertex_normals[tri_z];
                vn.x += normal_x;
                vn.y += normal_y;
                vn.z += normal_z;
                vn.magnitude += 1;
            } else {
                let draw_type = self.triangle_draw_type.as_ref().unwrap()[triangle];
                let lightness = light_mod
                    + (light_x * normal_x + light_y * normal_y + light_z * normal_z)
                        / (magnitude + magnitude / 2);
                self.triangle_hsl_a.as_mut().unwrap()[triangle] =
                    Model::mix_lightness(self.triangle_colours[triangle], lightness, draw_type);
            }
        }

        if flat_shading {
            self.handle_shading(light_mod, magnitude, light_x, light_y, light_z);
        } else {
            self.vertex_normal_offset = Some(self.vertex_normals.clone());
        }
        if flat_shading {
            self.calculate_diagonals();
        } else {
            self.calculate_diagonals_and_bounds();
        }
    }

    // Port of Model.handleShading() - resolves every (non flat-shaded-already) triangle's 3
    // triangleHSLA/B/C corners from its vertices' now-finished VertexNormal averages, then drops
    // the per-vertex/per-triangle skin and normal scratch data applyLighting/createBones needed
    // but rendering doesn't. Unlike Java, triangleColours is never nulled afterward even when no
    // triangle still needs it for texture lookup - that guard is a pure memory optimisation with
    // no behavioural effect (rasterise/clip_and_rasterise only ever read triangle_colours for the
    // textured draw types, exactly the triangles Java's own guard would have kept it alive for).
    pub(crate) fn handle_shading(
        &mut self,
        intensity: i32,
        falloff: i32,
        light_x: i32,
        light_y: i32,
        light_z: i32,
    ) {
        for triangle in 0..self.triangle_count as usize {
            let apply = self
                .triangle_draw_type
                .as_ref()
                .map(|d| d[triangle] & 1 == 0)
                .unwrap_or(true);
            if !apply {
                continue;
            }
            let x = self.triangle_x[triangle] as usize;
            let y = self.triangle_y[triangle] as usize;
            let z = self.triangle_z[triangle] as usize;
            let colour = self.triangle_colours[triangle];
            let draw_type = self
                .triangle_draw_type
                .as_ref()
                .map(|d| d[triangle])
                .unwrap_or(0);

            let vn = self.vertex_normals[x];
            let lightness = intensity
                + (light_x * vn.x + light_y * vn.y + light_z * vn.z) / (falloff * vn.magnitude);
            self.triangle_hsl_a.as_mut().unwrap()[triangle] =
                Model::mix_lightness(colour, lightness, draw_type);

            let vn = self.vertex_normals[y];
            let lightness = intensity
                + (light_x * vn.x + light_y * vn.y + light_z * vn.z) / (falloff * vn.magnitude);
            self.triangle_hsl_b.as_mut().unwrap()[triangle] =
                Model::mix_lightness(colour, lightness, draw_type);

            let vn = self.vertex_normals[z];
            let lightness = intensity
                + (light_x * vn.x + light_y * vn.y + light_z * vn.z) / (falloff * vn.magnitude);
            self.triangle_hsl_c.as_mut().unwrap()[triangle] =
                Model::mix_lightness(colour, lightness, draw_type);
        }

        self.vertex_normals = Vec::new();
        self.vertex_normal_offset = None;
        self.vertex_skins = None;
        self.triangle_skins = None;
    }

    // Java's `Animable.vertexNormals != null` check (shadeModels/method306/method307) - whether
    // apply_lighting(flatShading=false) has run (and handleShading hasn't yet consumed it).
    pub(crate) fn has_vertex_normals(&self) -> bool {
        !self.vertex_normals.is_empty()
    }

    // Java's `model.triangleColours == null` check (RSInterface.getAnimatedModel) - whether
    // handleShading has already resolved this model's per-triangle HSL. Java frees
    // triangleColours once handleShading no longer needs it for texture lookups, so a null check
    // there means "already lit, safe to render as-is"; this port deliberately never frees
    // triangle_colours (a no-op memory optimisation here, see handle_shading's own comment), so
    // triangle_hsl_a's presence is the real signal instead.
    pub(crate) fn is_lit(&self) -> bool {
        self.triangle_hsl_a.is_some()
    }

    fn mark_triangle_skip(&mut self, triangle: usize) {
        if self.triangle_draw_type.is_none() {
            self.triangle_draw_type = Some(vec![0; self.triangle_count as usize]);
        }
        self.triangle_draw_type.as_mut().unwrap()[triangle] = -1;
    }

    // Port of WorldController.mergeNormals() - blends the shared-corner lighting between two
    // adjacent objects' already-applyLighting'd (but not yet handleShading'd) models, so Gouraud
    // shading looks continuous across the seam instead of each object being lit in isolation.
    // `an_int_array_486/487`/`an_int_488` are WorldController's own anIntArray486/487/anInt488
    // scratch fields, threaded in by the caller.
    pub(crate) fn merge_normals(
        &mut self,
        second_model: &mut Model,
        pos_x: i32,
        pos_y: i32,
        pos_z: i32,
        flag: bool,
        an_int_array_486: &mut [i32],
        an_int_array_487: &mut [i32],
        an_int_488: &mut i32,
    ) {
        *an_int_488 += 1;
        let epoch = *an_int_488;
        let mut count = 0;
        let vertex_count = second_model.vertex_count as usize;

        for vertex in 0..self.vertex_count as usize {
            if self.vertex_normal_offset.as_ref().unwrap()[vertex].magnitude == 0 {
                continue;
            }
            let y = self.vertices_y[vertex] - pos_y;
            if y > second_model.max_y {
                continue;
            }
            let x = self.vertices_x[vertex] - pos_x;
            if x < second_model.min_x || x > second_model.max_x {
                continue;
            }
            let z = self.vertices_z[vertex] - pos_z;
            if z < second_model.min_z || z > second_model.max_z {
                continue;
            }
            for v in 0..vertex_count {
                let offset2 = second_model.vertex_normal_offset.as_ref().unwrap()[v];
                if x == second_model.vertices_x[v]
                    && z == second_model.vertices_z[v]
                    && y == second_model.vertices_y[v]
                    && offset2.magnitude != 0
                {
                    let offset1 = self.vertex_normal_offset.as_ref().unwrap()[vertex];
                    let vn = &mut self.vertex_normals[vertex];
                    vn.x += offset2.x;
                    vn.y += offset2.y;
                    vn.z += offset2.z;
                    vn.magnitude += offset2.magnitude;
                    let vn2 = &mut second_model.vertex_normals[v];
                    vn2.x += offset1.x;
                    vn2.y += offset1.y;
                    vn2.z += offset1.z;
                    vn2.magnitude += offset1.magnitude;
                    count += 1;
                    an_int_array_486[vertex] = epoch;
                    an_int_array_487[v] = epoch;
                }
            }
        }

        if count < 3 || !flag {
            return;
        }

        for triangle in 0..self.triangle_count as usize {
            if an_int_array_486[self.triangle_x[triangle] as usize] == epoch
                && an_int_array_486[self.triangle_y[triangle] as usize] == epoch
                && an_int_array_486[self.triangle_z[triangle] as usize] == epoch
            {
                self.mark_triangle_skip(triangle);
            }
        }

        for triangle in 0..second_model.triangle_count as usize {
            if an_int_array_487[second_model.triangle_x[triangle] as usize] == epoch
                && an_int_array_487[second_model.triangle_y[triangle] as usize] == epoch
                && an_int_array_487[second_model.triangle_z[triangle] as usize] == epoch
            {
                second_model.mark_triangle_skip(triangle);
            }
        }
    }

    // Port of Model.mixLightness() - resolves one vertex corner's lit colour: drawType&2 means
    // "flat-shaded, HSL carries lightness only" (127-lightness, clamped), otherwise blend
    // lightness into the colour's own lightness bits (bottom 7 bits), clamped to [2,126] so it
    // never goes fully black/white (that's reserved for texture-transparency sentinels).
    fn mix_lightness(colour: i32, lightness: i32, draw_type: i32) -> i32 {
        if draw_type & 2 == 2 {
            return 127 - lightness.clamp(0, 127);
        }
        let lightness = (lightness * (colour & 0x7f) >> 7).clamp(2, 126);
        (colour & 0xff80) + lightness
    }

    // Port of Model.createBones() - groups the raw per-vertex/per-triangle skin (bone) ids
    // decoded by Model::decode() into jagged "all vertex/triangle indices with this skin id"
    // lists, then drops the raw ids (matching Java nulling vertexSkins/triangleSkins once done -
    // nothing needs the flat form again after this).
    pub fn create_bones(&mut self) {
        if let Some(vertex_skins) = self.vertex_skins.take() {
            let mut counts = [0i32; 256];
            let mut highest = 0usize;
            for &skin in &vertex_skins {
                counts[skin as usize] += 1;
                if skin as usize > highest {
                    highest = skin as usize;
                }
            }
            let mut vertex_skin: Vec<Vec<i32>> = (0..=highest)
                .map(|skin| vec![0i32; counts[skin] as usize])
                .collect();
            let mut cursor = [0usize; 256];
            for (vertex, &skin) in vertex_skins.iter().enumerate() {
                let skin = skin as usize;
                vertex_skin[skin][cursor[skin]] = vertex as i32;
                cursor[skin] += 1;
            }
            self.vertex_skin = Some(vertex_skin);
        }
        if let Some(triangle_skins) = self.triangle_skins.take() {
            let mut counts = [0i32; 256];
            let mut highest = 0usize;
            for &skin in &triangle_skins {
                counts[skin as usize] += 1;
                if skin as usize > highest {
                    highest = skin as usize;
                }
            }
            let mut triangle_skin: Vec<Vec<i32>> = (0..=highest)
                .map(|skin| vec![0i32; counts[skin] as usize])
                .collect();
            let mut cursor = [0usize; 256];
            for (triangle, &skin) in triangle_skins.iter().enumerate() {
                let skin = skin as usize;
                triangle_skin[skin][cursor[skin]] = triangle as i32;
                cursor[skin] += 1;
            }
            self.triangle_skin = Some(triangle_skin);
        }
    }

    // Port of Model.applyTransformation() - plays one animation frame's bone transforms onto
    // this model's (already create_bones()'d) vertex groups. `vertex_modifier_*` is Java's
    // vertexModifierX/Y/Z - a static shared *within one frame's sequence of transformFrame
    // calls* (opcode 0 sets it, opcodes 2/3 consume it as their pivot) - threaded through as
    // plain locals here instead, since nothing needs it to outlive this call.
    pub fn apply_transformation(&mut self, frame_id: i32) {
        if self.vertex_skin.is_none() {
            return;
        }
        if frame_id == -1 {
            return;
        }
        let Some(animation_frame) = animation_for_frame_id(frame_id) else {
            return;
        };
        let skins = animation_frame.animation_skins.clone();
        let mut vertex_modifier_x = 0;
        let mut vertex_modifier_y = 0;
        let mut vertex_modifier_z = 0;
        for step_id in 0..animation_frame.frame_count as usize {
            let opcode = animation_frame.opcode_table[step_id] as usize;
            self.transform_frame(
                skins.opcodes[opcode],
                &skins.skin_list[opcode],
                animation_frame.transformation_x[step_id],
                animation_frame.transformation_y[step_id],
                animation_frame.transformation_z[step_id],
                &mut vertex_modifier_x,
                &mut vertex_modifier_y,
                &mut vertex_modifier_z,
            );
        }
    }

    // Port of Model.mixAnimationFrames() - blends frameId1's transforms (always applied) with
    // frameId2's (only the bone groups flow_control calls out, via the same "scan forward through
    // flow_control until it catches up" loop Java uses), e.g. a walk cycle's legs moving while an
    // attack animation's arms override on top.
    pub fn mix_animation_frames(
        &mut self,
        flow_control: Option<&[i32]>,
        frame_id_2: i32,
        frame_id_1: i32,
    ) {
        if frame_id_1 == -1 {
            return;
        }
        let Some(flow_control) = flow_control.filter(|_| frame_id_2 != -1) else {
            self.apply_transformation(frame_id_1);
            return;
        };
        let Some(animation_frame_1) = animation_for_frame_id(frame_id_1) else {
            return;
        };
        let Some(animation_frame_2) = animation_for_frame_id(frame_id_2) else {
            self.apply_transformation(frame_id_1);
            return;
        };
        let skins = animation_frame_1.animation_skins.clone();

        let mut vertex_modifier_x = 0;
        let mut vertex_modifier_y = 0;
        let mut vertex_modifier_z = 0;
        let mut counter = 0usize;
        let mut frame_count = flow_control[counter];
        counter += 1;
        for frame in 0..animation_frame_1.frame_count as usize {
            let skin = animation_frame_1.opcode_table[frame];
            while skin > frame_count {
                frame_count = flow_control[counter];
                counter += 1;
            }
            if skin != frame_count || skins.opcodes[skin as usize] == 0 {
                self.transform_frame(
                    skins.opcodes[skin as usize],
                    &skins.skin_list[skin as usize],
                    animation_frame_1.transformation_x[frame],
                    animation_frame_1.transformation_y[frame],
                    animation_frame_1.transformation_z[frame],
                    &mut vertex_modifier_x,
                    &mut vertex_modifier_y,
                    &mut vertex_modifier_z,
                );
            }
        }

        vertex_modifier_x = 0;
        vertex_modifier_y = 0;
        vertex_modifier_z = 0;
        counter = 0;
        frame_count = flow_control[counter];
        counter += 1;
        for frame in 0..animation_frame_2.frame_count as usize {
            let skin = animation_frame_2.opcode_table[frame];
            while skin > frame_count {
                frame_count = flow_control[counter];
                counter += 1;
            }
            if skin == frame_count || skins.opcodes[skin as usize] == 0 {
                self.transform_frame(
                    skins.opcodes[skin as usize],
                    &skins.skin_list[skin as usize],
                    animation_frame_2.transformation_x[frame],
                    animation_frame_2.transformation_y[frame],
                    animation_frame_2.transformation_z[frame],
                    &mut vertex_modifier_x,
                    &mut vertex_modifier_y,
                    &mut vertex_modifier_z,
                );
            }
        }
    }

    // Port of Model.transformFrame() - applies one bone-group transform step (opcode 0 = compute
    // this group's pivot/centroid, 1 = translate, 2 = rotate about the pivot, 3 = scale about the
    // pivot, 5 = fade alpha). Opcodes other than these 5 don't exist in this revision's animation
    // format, matching Java's own if-chain having no final else.
    #[allow(clippy::too_many_arguments)]
    fn transform_frame(
        &mut self,
        opcode: i32,
        skin_list: &[i32],
        vertex_transformation_x: i32,
        vertex_transformation_y: i32,
        vertex_transformation_z: i32,
        vertex_modifier_x: &mut i32,
        vertex_modifier_y: &mut i32,
        vertex_modifier_z: &mut i32,
    ) {
        let vertex_skin = self.vertex_skin.as_ref().unwrap();
        if opcode == 0 {
            let mut affected = 0;
            let mut sum_x = 0;
            let mut sum_y = 0;
            let mut sum_z = 0;
            for &skin_id in skin_list {
                if (skin_id as usize) < vertex_skin.len() {
                    for &vertex in &vertex_skin[skin_id as usize] {
                        sum_x += self.vertices_x[vertex as usize];
                        sum_y += self.vertices_y[vertex as usize];
                        sum_z += self.vertices_z[vertex as usize];
                        affected += 1;
                    }
                }
            }
            if affected > 0 {
                *vertex_modifier_x = sum_x / affected + vertex_transformation_x;
                *vertex_modifier_y = sum_y / affected + vertex_transformation_y;
                *vertex_modifier_z = sum_z / affected + vertex_transformation_z;
            } else {
                *vertex_modifier_x = vertex_transformation_x;
                *vertex_modifier_y = vertex_transformation_y;
                *vertex_modifier_z = vertex_transformation_z;
            }
            return;
        }
        if opcode == 1 {
            for &skin_id in skin_list {
                if (skin_id as usize) < vertex_skin.len() {
                    for &vertex in &vertex_skin[skin_id as usize] {
                        let vertex = vertex as usize;
                        self.vertices_x[vertex] += vertex_transformation_x;
                        self.vertices_y[vertex] += vertex_transformation_y;
                        self.vertices_z[vertex] += vertex_transformation_z;
                    }
                }
            }
            return;
        }
        if opcode == 2 {
            let sine_table = sine_table();
            let cosine_table = cosine_table();
            for &skin_id in skin_list {
                if (skin_id as usize) < vertex_skin.len() {
                    for &vertex in &vertex_skin[skin_id as usize] {
                        let vertex = vertex as usize;
                        self.vertices_x[vertex] -= *vertex_modifier_x;
                        self.vertices_y[vertex] -= *vertex_modifier_y;
                        self.vertices_z[vertex] -= *vertex_modifier_z;
                        let rotation_x = (vertex_transformation_x & 0xff) * 8;
                        let rotation_y = (vertex_transformation_y & 0xff) * 8;
                        let rotation_z = (vertex_transformation_z & 0xff) * 8;
                        if rotation_z != 0 {
                            let sine = sine_table[rotation_z as usize];
                            let cosine = cosine_table[rotation_z as usize];
                            let new_x = (self.vertices_y[vertex] * sine
                                + self.vertices_x[vertex] * cosine)
                                >> 16;
                            self.vertices_y[vertex] = (self.vertices_y[vertex] * cosine
                                - self.vertices_x[vertex] * sine)
                                >> 16;
                            self.vertices_x[vertex] = new_x;
                        }
                        if rotation_x != 0 {
                            let sine = sine_table[rotation_x as usize];
                            let cosine = cosine_table[rotation_x as usize];
                            let new_y = (self.vertices_y[vertex] * cosine
                                - self.vertices_z[vertex] * sine)
                                >> 16;
                            self.vertices_z[vertex] = (self.vertices_y[vertex] * sine
                                + self.vertices_z[vertex] * cosine)
                                >> 16;
                            self.vertices_y[vertex] = new_y;
                        }
                        if rotation_y != 0 {
                            let sine = sine_table[rotation_y as usize];
                            let cosine = cosine_table[rotation_y as usize];
                            let new_z = (self.vertices_z[vertex] * sine
                                + self.vertices_x[vertex] * cosine)
                                >> 16;
                            self.vertices_z[vertex] = (self.vertices_z[vertex] * cosine
                                - self.vertices_x[vertex] * sine)
                                >> 16;
                            self.vertices_x[vertex] = new_z;
                        }
                        self.vertices_x[vertex] += *vertex_modifier_x;
                        self.vertices_y[vertex] += *vertex_modifier_y;
                        self.vertices_z[vertex] += *vertex_modifier_z;
                    }
                }
            }
            return;
        }
        if opcode == 3 {
            for &skin_id in skin_list {
                if (skin_id as usize) < vertex_skin.len() {
                    for &vertex in &vertex_skin[skin_id as usize] {
                        let vertex = vertex as usize;
                        self.vertices_x[vertex] -= *vertex_modifier_x;
                        self.vertices_y[vertex] -= *vertex_modifier_y;
                        self.vertices_z[vertex] -= *vertex_modifier_z;
                        self.vertices_x[vertex] =
                            (self.vertices_x[vertex] * vertex_transformation_x) / 128;
                        self.vertices_y[vertex] =
                            (self.vertices_y[vertex] * vertex_transformation_y) / 128;
                        self.vertices_z[vertex] =
                            (self.vertices_z[vertex] * vertex_transformation_z) / 128;
                        self.vertices_x[vertex] += *vertex_modifier_x;
                        self.vertices_y[vertex] += *vertex_modifier_y;
                        self.vertices_z[vertex] += *vertex_modifier_z;
                    }
                }
            }
            return;
        }
        if opcode == 5 {
            if let (Some(triangle_skin), Some(triangle_alpha)) =
                (self.triangle_skin.as_ref(), self.triangle_alpha.as_mut())
            {
                for &skin_id in skin_list {
                    if (skin_id as usize) < triangle_skin.len() {
                        for &triangle in &triangle_skin[skin_id as usize] {
                            let triangle = triangle as usize;
                            triangle_alpha[triangle] = (triangle_alpha[triangle]
                                + vertex_transformation_x * 8)
                                .clamp(0, 255);
                        }
                    }
                }
            }
        }
    }

    pub fn rotate_90_degrees(&mut self) {
        for vertex in 0..self.vertex_count as usize {
            let vertex_x = self.vertices_x[vertex];
            self.vertices_x[vertex] = self.vertices_z[vertex];
            self.vertices_z[vertex] = -vertex_x;
        }
    }

    pub fn rotate_x(&mut self, angle: i32) {
        let sine = sine_table()[angle as usize];
        let cosine = cosine_table()[angle as usize];
        for vertex in 0..self.vertex_count as usize {
            let new_vertex_y =
                self.vertices_y[vertex] * cosine - self.vertices_z[vertex] * sine >> 16;
            self.vertices_z[vertex] =
                self.vertices_y[vertex] * sine + self.vertices_z[vertex] * cosine >> 16;
            self.vertices_y[vertex] = new_vertex_y;
        }
    }

    // Port of Model.calculateDiagonalsAndBounds() - calculateDiagonals() plus the min/max X/Z
    // vertex bounds (minX/maxX/minZ/maxZ), only needed by applyLighting's non-flat-shading path.
    // The sentinel starting values below are Java's literal hex constants `0xf423f`/`0xfff0bdc1`/
    // `0xfffe7961`/`0x1869f`, written here as their decimal (signed 32-bit) values instead - both
    // are exactly the same bits, decimal is just less error-prone to transcribe by hand.
    pub fn calculate_diagonals_and_bounds(&mut self) {
        self.model_height = 0;
        self.diagonal_2d_above_origin = 0;
        self.max_y = 0;
        self.min_x = 999_999; // 0xf423f
        self.max_x = -999_999; // 0xfff0bdc1
        self.max_z = -99_999; // 0xfffe7961
        self.min_z = 99_999; // 0x1869f
        for vertex in 0..self.vertex_count as usize {
            let x = self.vertices_x[vertex];
            let y = self.vertices_y[vertex];
            let z = self.vertices_z[vertex];
            if x < self.min_x {
                self.min_x = x;
            }
            if x > self.max_x {
                self.max_x = x;
            }
            if z < self.min_z {
                self.min_z = z;
            }
            if z > self.max_z {
                self.max_z = z;
            }
            if -y > self.model_height {
                self.model_height = -y;
            }
            if y > self.max_y {
                self.max_y = y;
            }
            let bounds = x * x + z * z;
            if bounds > self.diagonal_2d_above_origin {
                self.diagonal_2d_above_origin = bounds;
            }
        }
        self.diagonal_2d_above_origin = (self.diagonal_2d_above_origin as f64).sqrt() as i32;
        self.diagonal_3d_above_origin =
            ((self.diagonal_2d_above_origin * self.diagonal_2d_above_origin
                + self.model_height * self.model_height) as f64)
                .sqrt() as i32;
        self.diagonal_3d = self.diagonal_3d_above_origin
            + ((self.diagonal_2d_above_origin * self.diagonal_2d_above_origin
                + self.max_y * self.max_y) as f64)
                .sqrt() as i32;
    }

    // Port of Model.normalise() - re-derives modelHeight/the diagonal bounds after vertex
    // positions change (animation deformation, translate, ...), without touching minX/maxX/
    // minZ/maxZ (that's calculate_diagonals_and_bounds's job).
    pub fn normalise(&mut self) {
        self.model_height = 0;
        self.max_y = 0;
        for vertex in 0..self.vertex_count as usize {
            let y = self.vertices_y[vertex];
            if -y > self.model_height {
                self.model_height = -y;
            }
            if y > self.max_y {
                self.max_y = y;
            }
        }
        self.diagonal_3d_above_origin =
            (((self.diagonal_2d_above_origin * self.diagonal_2d_above_origin
                + self.model_height * self.model_height) as f64)
                .sqrt()
                + 0.99) as i32;
        self.diagonal_3d = self.diagonal_3d_above_origin
            + (((self.diagonal_2d_above_origin * self.diagonal_2d_above_origin
                + self.max_y * self.max_y) as f64)
                .sqrt()
                + 0.99) as i32;
    }

    // Port of Model.replaceWithModel() - copies another model's geometry/shading into `self` in
    // place. Java reuses resizable static scratch arrays for verticesX/Y/Z/triangleAlpha (a pure
    // memory-reuse optimisation); this just allocates fresh Vecs instead, matching every other
    // copy constructor's already-established simplification for Java's share-vs-copy flags.
    pub fn replace_with_model(&mut self, model: &Model, replace_alpha: bool) {
        self.vertex_count = model.vertex_count;
        self.triangle_count = model.triangle_count;
        self.textured_triangle_count = model.textured_triangle_count;
        // Cloned in full, NOT sliced down to vertex_count - source.vertices_x/y/z can be
        // new_merged's oversized pre-dedup buffer (see its own doc comment), and vertex_skin
        // (cloned below) was built from that same oversized buffer, so its bone groups can
        // reference padding indices past vertex_count. Slicing here left those indices pointing
        // past the end of a freshly-truncated Vec - caught by a real merged player appearance
        // model's bone groups panicking inside transform_frame once render_players actually
        // exercised Player::get_animated_model's replace_with_model call for the first time.
        self.vertices_x = model.vertices_x.clone();
        self.vertices_y = model.vertices_y.clone();
        self.vertices_z = model.vertices_z.clone();
        self.triangle_alpha = if replace_alpha {
            model.triangle_alpha.clone()
        } else {
            Some(match &model.triangle_alpha {
                None => vec![0; self.triangle_count as usize],
                Some(source) => source[..self.triangle_count as usize].to_vec(),
            })
        };
        self.triangle_draw_type = model.triangle_draw_type.clone();
        self.triangle_colours = model.triangle_colours.clone();
        self.triangle_priorities = model.triangle_priorities.clone();
        self.triangle_priority = model.triangle_priority;
        self.triangle_skin = model.triangle_skin.clone();
        self.vertex_skin = model.vertex_skin.clone();
        self.triangle_x = model.triangle_x.clone();
        self.triangle_y = model.triangle_y.clone();
        self.triangle_z = model.triangle_z.clone();
        self.triangle_hsl_a = model.triangle_hsl_a.clone();
        self.triangle_hsl_b = model.triangle_hsl_b.clone();
        self.triangle_hsl_c = model.triangle_hsl_c.clone();
        self.textured_triangle_points_x = model.textured_triangle_points_x.clone();
        self.textured_triangle_points_y = model.textured_triangle_points_y.clone();
        self.textured_triangle_points_z = model.textured_triangle_points_z.clone();
    }
}

// Port of Model's mouse-picking statics (`aBoolean1684`/`cursorX`/`cursorY`) - a caller passes
// `Some(PickRequest)` into render_at_point to mean "mouse-picking is enabled this render pass"
// (Java's `aBoolean1684`), with `cursor_x`/`cursor_y` the screen position to test against.
// render_at_point returns the hit `uid` (`Some`, at most one per call - matching Java's
// `resourceId[resourceCount++] = uid` only ever running once per model) instead of pushing onto a
// shared `resourceId[]`/`resourceCount` pair, so callers collect results after each call returns
// rather than needing a live mutable borrow of a shared accumulator alongside everything else a
// render traversal already borrows - see scene/WorldController.java's `request2DTrace`/
// `pick_resource_ids` for the real driver.
#[derive(Clone, Copy)]
pub struct PickRequest {
    pub cursor_x: i32,
    pub cursor_y: i32,
}

// Port of Model.method486() - a screen-space "is the cursor within this triangle" test: first
// rejects by the triangle's Y-span, then checks the cursor is to the left of at least one (but
// not all) of the triangle's vertices on X - not a true point-in-triangle test, just what Java's
// own pick code actually does.
fn point_in_triangle(
    cursor_x: i32,
    cursor_y: i32,
    y_a: i32,
    y_b: i32,
    y_c: i32,
    x_a: i32,
    x_b: i32,
    x_c: i32,
) -> bool {
    if cursor_y < y_a && cursor_y < y_b && cursor_y < y_c {
        return false;
    }
    if cursor_y > y_a && cursor_y > y_b && cursor_y > y_c {
        return false;
    }
    !(cursor_x < x_a && cursor_x < x_b && cursor_x < x_c)
        && (cursor_x <= x_a || cursor_x <= x_b || cursor_x <= x_c)
}

// Port of the per-vertex scratch Java keeps as static arrays (vertexScreenX/Y/Z, vertexMovedX/Y/
// Z, all sized 4096 and shared across every Model instance) - render_at_point/render_single each
// allocate one of these sized to just this model's own vertex_count instead, since nothing needs
// them to outlive one render call or be shared across models.
struct RenderScratch {
    vertex_screen_x: Vec<i32>,
    vertex_screen_y: Vec<i32>,
    vertex_screen_z: Vec<i32>,
    vertex_moved_x: Vec<i32>,
    vertex_moved_y: Vec<i32>,
    vertex_moved_z: Vec<i32>,
}

impl RenderScratch {
    fn new(vertex_count: usize) -> Self {
        RenderScratch {
            vertex_screen_x: vec![0; vertex_count],
            vertex_screen_y: vec![0; vertex_count],
            vertex_screen_z: vec![0; vertex_count],
            vertex_moved_x: vec![0; vertex_count],
            vertex_moved_y: vec![0; vertex_count],
            vertex_moved_z: vec![0; vertex_count],
        }
    }
}

// Port of Model's SINE/COSINE static aliases (`SINE = Rasterizer.SINE;` etc in Java's own static
// initializer) - transform_frame's rotate step (opcode 2) needs the same sine/cosine table
// Rasterizer computes, without threading a Rasterizer reference through every
// apply_transformation/mix_animation_frames call site (several of which predate this pass and
// don't have one in reach) - so this just recomputes the same values independently, matching
// Rasterizer::new()'s identical formula.
static SINE_TABLE: OnceLock<Vec<i32>> = OnceLock::new();
static COSINE_TABLE: OnceLock<Vec<i32>> = OnceLock::new();

fn sine_table() -> &'static [i32] {
    SINE_TABLE.get_or_init(|| {
        (0..2048)
            .map(|k: i32| (65536.0 * (k as f64 * 0.0030679615).sin()) as i32)
            .collect()
    })
}

fn cosine_table() -> &'static [i32] {
    COSINE_TABLE.get_or_init(|| {
        (0..2048)
            .map(|k: i32| (65536.0 * (k as f64 * 0.0030679615).cos()) as i32)
            .collect()
    })
}

// Port of Animation.java's static `animations` table (Animation.forFrameId). Unlike the model
// index above, this is populated once, eagerly, at boot (mirroring Java's own method529 being
// called for every fetched animation archive during startup, not lazily on first use) - so a
// plain OnceLock<AnimationTable> is enough, no Mutex needed once `init_animations` has run.
static ANIMATION_TABLE: OnceLock<AnimationTable> = OnceLock::new();

pub fn init_animations(table: AnimationTable) {
    let _ = ANIMATION_TABLE.set(table);
}

fn animation_for_frame_id(frame_id: i32) -> Option<&'static crate::animation::Animation> {
    if frame_id < 0 {
        return None;
    }
    ANIMATION_TABLE.get()?.for_frame_id(frame_id as usize)
}

// Port of ModelHeader.java - the parsed header of a model archive entry (offsets into the raw
// model data for each section - vertices, triangles, skins, textures, etc).
#[derive(Default, Clone)]
pub struct ModelHeader {
    pub model_data: Vec<u8>,
    pub vertex_count: i32,
    pub triangle_count: i32,
    pub textured_triangle_count: i32,
    pub vertex_direction_offset: i32,
    pub data_offset_x: i32,
    pub data_offset_y: i32,
    pub data_offset_z: i32,
    pub vertex_skin_offset: i32,
    pub triangle_data_offset: i32,
    pub triangle_type_offset: i32,
    pub colour_data_offset: i32,
    pub texture_pointer_offset: i32,
    pub triangle_priority_offset: i32,
    pub triangle_alpha_offset: i32,
    pub triangle_skin_offset: i32,
    pub textured_triangle_offset: i32,
}

impl ModelHeader {
    // Port of Model.loadModelHeader() - computes the byte-offset table for each model section
    // from the footer (last 18 bytes) and the per-section control bytes right before it. `None`
    // (a failed/missing fetch) decodes to the same all-zero-count header Java builds for that
    // case, so a subsequent Model::decode() produces a valid, empty (0 vertices/triangles) Model
    // rather than failing outright - matching Java's getModel() never returning null once the
    // header slot is populated at all, success or not.
    fn load(model_data: Option<Vec<u8>>) -> ModelHeader {
        let Some(model_data) = model_data else {
            return ModelHeader::default();
        };
        if model_data.len() < 18 {
            return ModelHeader::default();
        }

        let mut stream = Buffer::new(&model_data);
        stream.position = model_data.len() - 18;
        let vertex_count = stream.get_unsigned_le_short();
        let triangle_count = stream.get_unsigned_le_short();
        let textured_triangle_count = stream.get_unsigned_byte();
        let use_textures = stream.get_unsigned_byte();
        let use_triangle_priority = stream.get_unsigned_byte();
        let use_alpha = stream.get_unsigned_byte();
        let use_triangle_skins = stream.get_unsigned_byte();
        let use_vertex_skins = stream.get_unsigned_byte();
        let data_length_x = stream.get_unsigned_le_short();
        let data_length_y = stream.get_unsigned_le_short();
        let data_length_z = stream.get_unsigned_le_short();
        let data_length_triangle = stream.get_unsigned_le_short();

        let mut offset = 0;
        let vertex_direction_offset = offset;
        offset += vertex_count;
        let triangle_type_offset = offset;
        offset += triangle_count;
        let mut triangle_priority_offset = offset;
        if use_triangle_priority == 255 {
            offset += triangle_count;
        } else {
            triangle_priority_offset = -use_triangle_priority - 1;
        }
        let mut triangle_skin_offset = offset;
        if use_triangle_skins == 1 {
            offset += triangle_count;
        } else {
            triangle_skin_offset = -1;
        }
        let mut texture_pointer_offset = offset;
        if use_textures == 1 {
            offset += triangle_count;
        } else {
            texture_pointer_offset = -1;
        }
        let mut vertex_skin_offset = offset;
        if use_vertex_skins == 1 {
            offset += vertex_count;
        } else {
            vertex_skin_offset = -1;
        }
        let mut triangle_alpha_offset = offset;
        if use_alpha == 1 {
            offset += triangle_count;
        } else {
            triangle_alpha_offset = -1;
        }
        let triangle_data_offset = offset;
        offset += data_length_triangle;
        let colour_data_offset = offset;
        offset += triangle_count * 2;
        let textured_triangle_offset = offset;
        offset += textured_triangle_count * 6;
        let data_offset_x = offset;
        offset += data_length_x;
        let data_offset_y = offset;
        offset += data_length_y;
        let data_offset_z = offset;
        offset += data_length_z;
        let _ = offset;

        ModelHeader {
            model_data,
            vertex_count,
            triangle_count,
            textured_triangle_count,
            vertex_direction_offset,
            data_offset_x,
            data_offset_y,
            data_offset_z,
            vertex_skin_offset,
            triangle_data_offset,
            triangle_type_offset,
            colour_data_offset,
            texture_pointer_offset,
            triangle_priority_offset,
            triangle_alpha_offset,
            triangle_skin_offset,
            textured_triangle_offset,
        }
    }
}

struct ModelIndexState {
    cache_dir: PathBuf,
    file_cache: Option<FileCache>,
    headers: Vec<Option<ModelHeader>>,
}

impl ModelIndexState {
    fn file_cache(&mut self) -> &mut FileCache {
        self.file_cache.get_or_insert_with(|| {
            let dat_path = self.cache_dir.join("main_file_cache.dat");
            let idx_path = self.cache_dir.join("main_file_cache.idx1");
            let data_file = OpenOptions::new()
                .read(true)
                .open(&dat_path)
                .unwrap_or_else(|e| panic!("failed to open {}: {}", dat_path.display(), e));
            let index_file = OpenOptions::new()
                .read(true)
                .open(&idx_path)
                .unwrap_or_else(|e| panic!("failed to open {}: {}", idx_path.display(), e));
            FileCache::new(data_file, index_file, 2)
        })
    }

    // Port of the "ensure modelHeaders[model] is populated" half shared by Model.getModel() and
    // Model.isCached() - see `init`'s doc comment for why this resolves synchronously.
    fn ensure_header(&mut self, id: i32) -> bool {
        if id < 0 || id as usize >= self.headers.len() {
            return false;
        }
        if self.headers[id as usize].is_none() {
            // On-demand file types (models included) are stored gzip-compressed on top of
            // FileCache's own sector-chain layer - matches OnDemandFetcher::get_next_node's
            // gunzip step (same thing game_screen.rs's own gunzip() does for map data).
            let data = self
                .file_cache()
                .decompress(id)
                .and_then(|raw| gunzip(&raw));
            self.headers[id as usize] = Some(ModelHeader::load(data));
        }
        true
    }
}

fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    GzDecoder::new(data).read_to_end(&mut output).ok()?;
    Some(output)
}

static MODEL_INDEX: OnceLock<Mutex<ModelIndexState>> = OnceLock::new();

// Port of Model.init(modelCount, requester) - sets up the global per-id header table get_model()/
// is_cached() populate lazily (mirroring Java's own static `modelHeaders` table - there is only
// ever one, loaded once at startup, so a global here is the faithful port, not a deviation).
//
// One real behavioral difference from Java: Java's `requester.request(model)` only queues a
// fetch - the header shows up later, asynchronously, whenever the on-demand response arrives.
// This port has no live on-demand network protocol (see AGENTS.md), so a model is instead
// resolved synchronously against the local cache the first time anything asks for it - available
// on that same call, not "try again next tick" like Java.
pub fn init(cache_dir: &Path, model_count: usize) {
    let _ = MODEL_INDEX.set(Mutex::new(ModelIndexState {
        cache_dir: cache_dir.to_path_buf(),
        file_cache: None,
        headers: vec![None; model_count],
    }));
}

#[cfg(test)]
mod model_decode_test {
    use super::*;

    // Port of Model.method486() - pure screen-space geometry, no real cache needed. A right
    // triangle at y=[0,10,10], x=[0,0,10]: inside, left-of (fails the Y-span check indirectly via
    // the X-side check), and above (fails the Y-span check directly).
    #[test]
    fn point_in_triangle_matches_java_method486() {
        assert!(point_in_triangle(2, 5, 0, 10, 10, 0, 0, 10));
        assert!(!point_in_triangle(-5, 5, 0, 10, 10, 0, 0, 10));
        assert!(!point_in_triangle(5, -5, 0, 10, 10, 0, 0, 10));
    }

    // Exercises render_at_point's mouse-pick bounding-box precheck end to end against a hand-built
    // single-triangle model (no real cache needed) - a `single_tile` object records a hit through
    // the bbox check alone, without needing the (separately unit-tested above) per-triangle
    // point_in_triangle fallback.
    #[test]
    fn render_at_point_records_a_pick_hit_under_the_cursor() {
        let mut rasterizer = Rasterizer::new(true);
        rasterizer.set_bounds(256, 256);
        let mut drawing_area = DrawingArea::new(256, 256);
        drawing_area.set_drawing_area(256, 0, 256, 0);

        let mut model = Model {
            vertex_count: 3,
            vertices_x: vec![-50, 50, 0],
            vertices_y: vec![-50, -50, 50],
            vertices_z: vec![0, 0, 0],
            triangle_count: 1,
            triangle_x: vec![0],
            triangle_y: vec![1],
            triangle_z: vec![2],
            triangle_colours: vec![0],
            single_tile: true,
            ..Default::default()
        };
        model.calculate_diagonals_and_bounds();

        // No pitch/yaw (sine[0]=0, cosine[0]=65536 exactly) and the object placed 1000 units out
        // along the `y` world-position param, which (with zero pitch) maps straight onto the
        // camera-depth axis - easy to hand-verify against the frustum checks above it, unlike the
        // 45-degree-pitch setup `renders_real_lit_models_without_panicking` uses (proven to work
        // for *some* real models, but not derived to guarantee any specific one stays in frustum).
        let sine = sine_table();
        let cosine = cosine_table();
        let hit = PickRequest {
            cursor_x: 128,
            cursor_y: 127,
        };
        let result = model.render_at_point(
            &mut rasterizer,
            &mut drawing_area,
            0,
            sine[0],
            cosine[0],
            sine[0],
            cosine[0],
            0,
            0,
            1000,
            7,
            Some(hit),
        );
        assert_eq!(
            result,
            Some(7),
            "cursor centred on the model's bounding box should record a pick hit"
        );

        let miss = PickRequest {
            cursor_x: 0,
            cursor_y: 0,
        };
        let result = model.render_at_point(
            &mut rasterizer,
            &mut drawing_area,
            0,
            sine[0],
            cosine[0],
            sine[0],
            cosine[0],
            0,
            0,
            1000,
            7,
            Some(miss),
        );
        assert_eq!(
            result, None,
            "cursor far outside the model's bounding box should not record a pick hit"
        );
    }

    // Ignored by default since it needs a real cache (e.g. `cache/`) populated with model data -
    // run with `cargo test -- --ignored`. Scans a range of ids rather than asserting on specific
    // known-good ones, since this port doesn't depend on any particular revision's cache content
    // matching a fixed id.
    #[test]
    #[ignore]
    fn decodes_real_model_geometry_without_panicking() {
        init(Path::new("cache"), 20000);
        let mut real_geometry_count = 0;
        for id in 0..20000 {
            let Some(model) = Model::get_model(id) else {
                continue;
            };
            // Sane bounds for any real 317-era model, not just "non-negative" - catches the kind
            // of garbage-header bug (tens of thousands of vertices in a ~1KB file) this test
            // originally caught before the gunzip fix.
            assert!(
                model.vertex_count >= 0 && model.vertex_count < 10000,
                "id {id}: implausible vertex_count {}",
                model.vertex_count
            );
            assert!(
                model.triangle_count >= 0 && model.triangle_count < 10000,
                "id {id}: implausible triangle_count {}",
                model.triangle_count
            );
            assert_eq!(model.vertices_x.len(), model.vertex_count as usize);
            assert_eq!(model.triangle_x.len(), model.triangle_count as usize);
            if model.vertex_count > 0 && model.triangle_count > 0 {
                real_geometry_count += 1;
            }
        }
        assert!(
            real_geometry_count > 0,
            "expected at least one model id to decode with real vertices/triangles"
        );
        println!("decoded {real_geometry_count} models with real geometry");
    }

    // Ignored by default since it needs a real cache - run with `cargo test -- --ignored`.
    // Builds a real AnimationTable the same way boot.rs does (minus the on-demand bit-flag
    // gating - just decodes every animation archive id that exists), then runs create_bones +
    // apply_transformation against every skinned model it finds (up to a cap), checking it
    // never panics and never produces an implausible vertex coordinate. Doesn't require every
    // model/frame pairing to actually move vertices (a frame's skeleton may not match a given
    // model's skin ids at all - Java tolerates that silently too, see transform_frame's bounds
    // guards) - only that at least one of them does, proving the deformation pipeline is live.
    #[test]
    #[ignore]
    fn animates_a_real_skinned_model_without_panicking() {
        use crate::cache::FileCache;
        use std::fs::OpenOptions;

        let cache_dir = Path::new("cache");
        let data_file = OpenOptions::new()
            .read(true)
            .open(cache_dir.join("main_file_cache.dat"))
            .unwrap();
        let index_file = OpenOptions::new()
            .read(true)
            .open(cache_dir.join("main_file_cache.idx2"))
            .unwrap();
        let mut anim_cache = FileCache::new(data_file, index_file, 3);
        let mut animation_table = AnimationTable::init(20000);
        let mut decoded_any = false;
        for id in 0..20000 {
            if let Some(data) = anim_cache.decompress(id).and_then(|raw| gunzip(&raw)) {
                animation_table.decode(&data);
                decoded_any = true;
            }
        }
        assert!(
            decoded_any,
            "expected at least one animation archive to decode"
        );
        init_animations(animation_table);

        init(cache_dir, 20000);
        let mut tested_skinned_models = 0;
        let mut moved_at_least_once = false;
        for model_id in 0..20000 {
            let Some(mut model) = Model::get_model(model_id) else {
                continue;
            };
            if model.vertex_skins.is_none() {
                continue;
            }
            let vertices_before: Vec<(i32, i32, i32)> = (0..model.vertex_count as usize)
                .map(|v| {
                    (
                        model.vertices_x[v],
                        model.vertices_y[v],
                        model.vertices_z[v],
                    )
                })
                .collect();
            model.create_bones();
            assert!(
                model.vertex_skin.is_some(),
                "model {model_id}: create_bones should have populated vertex_skin"
            );

            let Some(frame_id) = (0..2000).find(|&f| animation_for_frame_id(f).is_some()) else {
                continue;
            };
            model.apply_transformation(frame_id);
            for v in 0..model.vertex_count as usize {
                assert!(
                    model.vertices_x[v].abs() < 1_000_000
                        && model.vertices_y[v].abs() < 1_000_000
                        && model.vertices_z[v].abs() < 1_000_000,
                    "model {model_id} frame {frame_id} vertex {v}: implausible coordinate after apply_transformation"
                );
            }
            tested_skinned_models += 1;
            if (0..model.vertex_count as usize).any(|v| {
                (
                    model.vertices_x[v],
                    model.vertices_y[v],
                    model.vertices_z[v],
                ) != vertices_before[v]
            }) {
                moved_at_least_once = true;
            }
            if tested_skinned_models >= 20 {
                break;
            }
        }
        assert!(
            tested_skinned_models > 0,
            "expected at least one skinned model to be tested against a real animation frame"
        );
        assert!(
            moved_at_least_once,
            "expected at least one tested model/frame pairing to actually move a vertex"
        );
        println!("animated {tested_skinned_models} skinned models without panicking");
    }

    // Ignored by default since it needs a real cache - run with `cargo test -- --ignored`.
    // Exercises new_merged/new_transformed/new_adjusted against real decoded models, checking
    // the counts/dedup/zero-filling behaviour each is supposed to have, not just "doesn't panic".
    #[test]
    #[ignore]
    fn copy_constructors_merge_transform_and_adjust_real_models_without_panicking() {
        init(Path::new("cache"), 20000);
        let mut real_models: Vec<Model> = Vec::new();
        for id in 0..20000 {
            let Some(model) = Model::get_model(id) else {
                continue;
            };
            if model.vertex_count > 0 && model.triangle_count > 0 {
                real_models.push(model);
            }
            if real_models.len() >= 2 {
                break;
            }
        }
        assert!(
            real_models.len() >= 2,
            "expected at least two real models with geometry to test the copy constructors against"
        );
        let a = real_models[0].clone();
        let b = real_models[1].clone();

        let merged = Model::new_merged(&[Some(a.clone()), Some(b.clone())]);
        assert_eq!(merged.triangle_count, a.triangle_count + b.triangle_count);
        assert!(merged.vertex_count > 0 && merged.vertex_count <= a.vertex_count + b.vertex_count);
        // vertices_x/y/z are allocated at the pre-dedup capacity, not vertex_count - see
        // new_merged's own comment on this real Java quirk.
        assert_eq!(
            merged.vertices_x.len(),
            (a.vertex_count + b.vertex_count) as usize
        );
        for i in 0..merged.triangle_count as usize {
            assert!((merged.triangle_x[i] as usize) < merged.vertex_count as usize);
            assert!((merged.triangle_y[i] as usize) < merged.vertex_count as usize);
            assert!((merged.triangle_z[i] as usize) < merged.vertex_count as usize);
        }

        let shared = Model::new_transformed(true, true, false, &a);
        assert_eq!(shared.vertex_count, a.vertex_count);
        assert_eq!(shared.triangle_count, a.triangle_count);
        assert_eq!(shared.triangle_alpha.is_some(), a.triangle_alpha.is_some());

        let copied = Model::new_transformed(false, false, true, &a);
        assert_eq!(copied.vertex_count, a.vertex_count);
        let copied_alpha = copied
            .triangle_alpha
            .expect("flag1=false should always produce Some(alpha)");
        assert_eq!(copied_alpha.len(), a.triangle_count as usize);
        if a.triangle_alpha.is_none() {
            assert!(
                copied_alpha.iter().all(|&v| v == 0),
                "zero-filled alpha expected when source had none"
            );
        }

        let adjusted_shared = Model::new_adjusted(false, false, &a);
        assert_eq!(adjusted_shared.vertex_count, a.vertex_count);
        assert_eq!(
            adjusted_shared.triangle_hsl_a.is_some(),
            a.triangle_hsl_a.is_some()
        );

        let adjusted_lit = Model::new_adjusted(true, true, &a);
        assert_eq!(adjusted_lit.vertex_count, a.vertex_count);
        let hsl_a = adjusted_lit
            .triangle_hsl_a
            .expect("flag1=true should always produce Some(triangleHslA)");
        assert_eq!(hsl_a.len(), a.triangle_count as usize);
        if a.triangle_hsl_a.is_none() {
            assert!(
                hsl_a.iter().all(|&v| v == 0),
                "zero-filled hsl expected since apply_lighting never populated the source"
            );
        }
        assert_eq!(adjusted_lit.vertex_normals.len(), a.vertex_count as usize);

        println!(
            "copy constructors ok: merged {} triangles from models of {} and {} triangles",
            merged.triangle_count, a.triangle_count, b.triangle_count
        );
    }

    // Ignored by default since it needs a real cache - run with `cargo test -- --ignored`.
    // Exercises the real render pipeline (render_single/render_at_point -> rasterize_triangles ->
    // rasterise/clip_and_rasterise) against real decoded+lit models, checking it never panics and
    // that at least one configuration actually paints pixels - not just "doesn't crash" but
    // "produces real output". render_at_point's camera params mirror a real call site
    // (WorldController's renderTile: curveY in [128,384] for pitch, curveX in [0,2047] for yaw -
    // see scene.rs's own render() for the equivalent Rust constants).
    #[test]
    #[ignore]
    fn renders_real_lit_models_without_panicking() {
        use crate::cache::FileCache;
        use std::fs::OpenOptions;

        init(Path::new("cache"), 20000);

        // Real textures + palette loaded the same way the rasterizer test does, since some
        // models use textured triangles (draw type 2/3) and ensure_texture_loaded would panic on
        // an unloaded texture_id otherwise.
        let cache_dir = Path::new("cache");
        let data_file = OpenOptions::new()
            .read(true)
            .open(cache_dir.join("main_file_cache.dat"))
            .unwrap();
        let index_file = OpenOptions::new()
            .read(true)
            .open(cache_dir.join("main_file_cache.idx0"))
            .unwrap();
        let mut config_cache = FileCache::new(data_file, index_file, 1);
        let textures_data = config_cache
            .decompress(6)
            .expect("textures archive (index 6) missing from idx0");
        let archive_textures = crate::cache::Archive::new(textures_data);

        let mut rasterizer = Rasterizer::new(true);
        rasterizer.unpack_textures(&archive_textures);
        rasterizer.calculate_palette(0.8);
        rasterizer.reset_textures();
        rasterizer.set_bounds(256, 256);
        let mut drawing_area = DrawingArea::new(256, 256);
        // DrawingArea::new's default_drawing_area_size leaves viewport_centre_y at 0, faithfully
        // matching Java's own defaultDrawingAreaSize() never setting it either (only
        // setDrawingArea does) - set it explicitly here or render_at_point's vertical frustum
        // check would always reject against a 0-height viewport.
        drawing_area.set_drawing_area(256, 0, 256, 0);

        let mut tested = 0;
        let mut painted_any = false;
        for model_id in 0..20000 {
            let Some(mut model) = Model::get_model(model_id) else {
                continue;
            };
            if model.vertex_count == 0 || model.triangle_count == 0 {
                continue;
            }
            model.apply_lighting(64, 850, -30, -50, -30, true);
            assert!(
                model.triangle_hsl_a.is_some(),
                "model {model_id}: apply_lighting should always populate triangle_hsl_a"
            );

            model.render_single(&mut rasterizer, &mut drawing_area, 0, 0, 0, 0, 0, 500);

            let sine = sine_table();
            let cosine = cosine_table();
            model.render_at_point(
                &mut rasterizer,
                &mut drawing_area,
                0,
                sine[256],
                cosine[256],
                sine[0],
                cosine[0],
                0,
                1000,
                0,
                0,
                None,
            );
            // Close enough that a model wider/taller than ~120 units pushes some vertices behind
            // the near plane (z < 50), exercising clip_and_rasterise (method485) too.
            model.render_at_point(
                &mut rasterizer,
                &mut drawing_area,
                0,
                sine[256],
                cosine[256],
                sine[0],
                cosine[0],
                0,
                60,
                0,
                0,
                None,
            );

            if drawing_area.pixels.iter().any(|&p| p != 0) {
                painted_any = true;
            }
            tested += 1;
            if tested >= 25 {
                break;
            }
        }
        assert!(
            tested > 0,
            "expected at least one real model with geometry to test rendering against"
        );
        assert!(
            painted_any,
            "expected at least one tested model to actually paint a pixel via render_single or render_at_point"
        );
        println!("rendered {tested} real lit models without panicking");
    }
}

// Port of VertexNormal.java - a single vertex's averaged face-normal + magnitude, used by
// Model's (unported) Gouraud-shading lighting pass. Pure data, no behavior of its own.
#[derive(Default, Clone, Copy)]
pub struct VertexNormal {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub magnitude: i32,
}

// Port of Animable.java - the shared base every renderable world object (Item, GameObject,
// StationaryGraphic, Projectile, the root-package NPC/Player, ...) extends in Java for its
// getRotatedModel()/renderAtPoint() pair, overriding getRotatedModel() per concrete subclass.
// Most concrete types (Item, StationaryGraphic, Projectile, net::Npc/net::Player) don't need
// Animable at all - each already has its own direct get_rotated_model/get_child_model method,
// called straight from its own owner, with no caller needing to hold one of several possible
// concrete types behind one handle. `scene_object.rs`'s placement records are the one real
// exception: Region.renderObject() assigns a Wall/WallDecoration/GroundDecoration/
// InteractiveObject's `renderable` field to *either* a plain `Model` (no animation/children) *or*
// a fresh `GameObject` (animated/childed) depending on the object definition - genuine runtime
// polymorphism between two different concrete types behind one field. `AnimableKind` is that
// polymorphism, implemented as an enum (no other concrete Animable subtype ever reaches this
// field in the current call graph, so there's nothing else to add a variant for yet).
#[derive(Clone)]
pub enum AnimableKind {
    Model(Model),
    GameObject(crate::game_object::GameObject),
}

#[derive(Clone)]
pub struct Animable {
    pub vertex_normals: Vec<VertexNormal>,
    pub model_height: i32,
    kind: AnimableKind,
}

impl Animable {
    pub fn from_model(model: Model) -> Self {
        Animable {
            vertex_normals: Vec::new(),
            model_height: model.model_height,
            kind: AnimableKind::Model(model),
        }
    }

    pub fn from_game_object(game_object: crate::game_object::GameObject) -> Self {
        Animable {
            vertex_normals: Vec::new(),
            model_height: 1000,
            kind: AnimableKind::GameObject(game_object),
        }
    }

    // Java's `animable instanceof Model` check (Region.renderObject's type-10/11 shadow-footprint
    // block) - only the already-resolved static Model case can answer without re-stepping a
    // GameObject's animation; the GameObject case re-fetches its own model_at separately there.
    pub fn as_static_model(&self) -> Option<&Model> {
        match &self.kind {
            AnimableKind::Model(m) => Some(m),
            AnimableKind::GameObject(_) => None,
        }
    }

    pub fn as_static_model_mut(&mut self) -> Option<&mut Model> {
        match &mut self.kind {
            AnimableKind::Model(m) => Some(m),
            AnimableKind::GameObject(_) => None,
        }
    }

    // Port of the abstract Animable.getRotatedModel(), dispatched per AnimableKind variant.
    // GameObject::get_rotated_model steps its own animation frame as a side effect (matching
    // Java's GameObject.getRotatedModel() doing the same inline) - calling this twice per frame
    // for the same object would double-advance its animation, so callers must resolve once and
    // reuse the result (render_at_point below does exactly that).
    fn get_rotated_model(
        &mut self,
        index: &crate::definition::GameObjectDefinitionIndex,
        animations: &[crate::definition::AnimationSequence],
        current_tick: i32,
    ) -> Option<Model> {
        match &mut self.kind {
            AnimableKind::Model(m) => Some(m.clone()),
            AnimableKind::GameObject(go) => {
                let frame_id = go.step_animation(current_tick, animations);
                go.get_rotated_model(index, frame_id)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_at_point(
        &mut self,
        index: &crate::definition::GameObjectDefinitionIndex,
        animations: &[crate::definition::AnimationSequence],
        current_tick: i32,
        rasterizer: &mut Rasterizer,
        drawing_area: &mut DrawingArea,
        i: i32,
        j: i32,
        k: i32,
        l: i32,
        i1: i32,
        j1: i32,
        z: i32,
        y: i32,
        uid: i32,
        pick: Option<PickRequest>,
    ) -> Option<i32> {
        if let Some(model) = self.get_rotated_model(index, animations, current_tick) {
            self.model_height = model.model_height;
            model.render_at_point(
                rasterizer,
                drawing_area,
                i,
                j,
                k,
                l,
                i1,
                j1,
                z,
                y,
                uid,
                pick,
            )
        } else {
            None
        }
    }
}
