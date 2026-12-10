mod minesweeper_core;

use jni::objects::{JByteBuffer, JClass};
use jni::sys::{jfloatArray, jint};
use jni::JNIEnv;
use minesweeper_core::{classify_tile_rgb, estimate_grid_period_f32, Cell, TileVerdict, WorldBoard};
use std::collections::HashMap;

struct RawCell {
    col: usize,
    row: usize,
    colored_cell: Option<Cell>,
    p75_luma: f32,
}

#[no_mangle]
pub extern "system" fn Java_com_sw_overlay_NativeSolver_analyzeFrame<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    buffer: JByteBuffer<'local>,
    width: jint,
    height: jint,
    row_stride: jint,
) -> jfloatArray {
    let empty = |e: &JNIEnv| e.new_float_array(0).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut());

    if width <= 0 || height <= 0 || row_stride < width * 4 {
        return empty(&env);
    }

    let ptr = match env.get_direct_buffer_address(&buffer) {
        Ok(p) => p,
        Err(_) => return empty(&env),
    };
    let cap = match env.get_direct_buffer_capacity(&buffer) {
        Ok(c) => c,
        Err(_) => return empty(&env),
    };

    let wu = width as usize;
    let hu = height as usize;
    let stride = row_stride as usize;
    if cap < stride * (hu - 1) + wu * 4 {
        return empty(&env);
    }

    let pixels = unsafe { std::slice::from_raw_parts(ptr, cap) };
    let out = analyze_rgba(pixels, wu, hu, stride);

    match env.new_float_array(out.len() as i32) {
        Ok(arr) => {
            let _ = env.set_float_array_region(&arr, 0, &out);
            arr.into_raw()
        }
        Err(_) => empty(&env),
    }
}

fn analyze_rgba(pixels: &[u8], wu: usize, hu: usize, stride: usize) -> Vec<f32> {
    #[inline(always)]
    fn px(pixels: &[u8], stride: usize, x: usize, y: usize) -> [u8; 4] {
        let i = y * stride + x * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    let roi_x0 = wu * 10 / 100;
    let roi_x1 = wu * 82 / 100;
    let roi_y0 = hu * 12 / 100;
    let roi_y1 = hu * 86 / 100;

    if roi_x1 <= roi_x0 + 2 || roi_y1 <= roi_y0 + 2 {
        return Vec::new();
    }

    let mut edge_x = vec![0.0f32; roi_x1 - roi_x0];
    let mut edge_y = vec![0.0f32; roi_y1 - roi_y0];

    for y in roi_y0..roi_y1 {
        for x in roi_x0..roi_x1 {
            let p = px(pixels, stride, x, y);
            if is_sky(p) || is_black(p) {
                continue;
            }
            let lum_l = luma(px(pixels, stride, x - 1, y));
            let lum_r = luma(px(pixels, stride, x + 1, y));
            let lum_u = luma(px(pixels, stride, x, y - 1));
            let lum_d = luma(px(pixels, stride, x, y + 1));

            edge_x[x - roi_x0] += (lum_r - lum_l).abs();
            edge_y[y - roi_y0] += (lum_d - lum_u).abs();
        }
    }

    let min_tile = (hu / 28).max(16);
    let max_tile = ((roi_y1 - roi_y0) * 45 / 100).max(min_tile + 10);

    let mut tile_w_f = estimate_grid_period_f32(&edge_x, min_tile, max_tile).unwrap_or(60.0);
    let mut tile_h_f = estimate_grid_period_f32(&edge_y, min_tile, max_tile).unwrap_or(tile_w_f);
    if tile_w_f < tile_h_f * 0.65 {
        tile_w_f *= 2.0;
    } else if tile_h_f < tile_w_f * 0.65 {
        tile_h_f *= 2.0;
    }
    let tile_w_bins = (tile_w_f.round() as usize).max(8);
    let tile_h_bins = (tile_h_f.round() as usize).max(8);

    // Map an absolute pixel position to a phase bin proportionally, so phases
    // in [bins, period) no longer wrap into bin 0.
    let bin_of = |pos: f32, period: f32, bins: usize| -> usize {
        let phase = pos % period;
        (((phase / period) * bins as f32) as usize).min(bins - 1)
    };

    let mut fx_edge = vec![0.0f32; tile_w_bins];
    let mut fy_edge = vec![0.0f32; tile_h_bins];
    for (i, &v) in edge_x.iter().enumerate() {
        fx_edge[bin_of((roi_x0 + i) as f32, tile_w_f, tile_w_bins)] += v;
    }
    for (i, &v) in edge_y.iter().enumerate() {
        fy_edge[bin_of((roi_y0 + i) as f32, tile_h_f, tile_h_bins)] += v;
    }

    let mut hx = vec![0.0f32; tile_w_bins];
    let mut hy = vec![0.0f32; tile_h_bins];
    for y in roi_y0..roi_y1 {
        for x in roi_x0..roi_x1 {
            let p = px(pixels, stride, x, y);
            if is_sky(p) || is_black(p) {
                continue;
            }
            let sat = pixel_sat(p);
            if sat > 32 {
                hx[bin_of(x as f32, tile_w_f, tile_w_bins)] += sat as f32;
                hy[bin_of(y as f32, tile_h_f, tile_h_bins)] += sat as f32;
            }
        }
    }

    let mut hx_s = hx.clone();
    hx_s.sort_unstable_by(|a, b| a.total_cmp(b));
    let med_x = hx_s[hx_s.len() / 2];

    let mut hy_s = hy.clone();
    hy_s.sort_unstable_by(|a, b| a.total_cmp(b));
    let med_y = hy_s[hy_s.len() / 2];

    fn refine_peak(hist: &[f32], peak: usize) -> f32 {
        if peak > 0 && peak + 1 < hist.len() {
            let (l, c, r) = (hist[peak - 1], hist[peak], hist[peak + 1]);
            let denom = l - 2.0 * c + r;
            if denom.abs() > 1e-6 {
                return peak as f32 + (0.5 * (l - r) / denom).clamp(-0.5, 0.5);
            }
        }
        peak as f32
    }

    let peak_x = (0..tile_w_bins)
        .filter(|&i| hx[i] <= med_x)
        .max_by(|&a, &b| fx_edge[a].total_cmp(&fx_edge[b]))
        .unwrap_or(0);
    let peak_y = (0..tile_h_bins)
        .filter(|&i| hy[i] <= med_y)
        .max_by(|&a, &b| fy_edge[a].total_cmp(&fy_edge[b]))
        .unwrap_or(0);
    // Convert the edge-phase bin back to a sub-pixel offset in capture pixels.
    let off_x = refine_peak(&fx_edge, peak_x) / tile_w_bins as f32 * tile_w_f;
    let off_y = refine_peak(&fy_edge, peak_y) / tile_h_bins as f32 * tile_h_f;

    let hud_top = hu * 15 / 100;
    let hud_bottom = hu * 84 / 100;
    let max_x = wu * 82 / 100;
    // Only emit tiles that fit inside the calibrated region.
    let cols = (((max_x as f32 - off_x) / tile_w_f).max(0.0)) as usize;
    let rows = (((hud_bottom as f32 - off_y) / tile_h_f).max(0.0)) as usize;

    let mut raw_cells: Vec<RawCell> = Vec::with_capacity(cols * rows);
    let mut opened_lumas: Vec<f32> = Vec::new();
    let mut lums_scratch: Vec<f32> = Vec::with_capacity(tile_w_bins * tile_h_bins);
    let mut top_colored: Vec<(i32, [u8; 3])> = Vec::with_capacity(64);

    for r in 0..rows {
        let y0 = (off_y + r as f32 * tile_h_f).round() as usize;
        if y0 < hud_top || y0 + tile_h_bins > hud_bottom {
            continue;
        }
        for c in 0..cols {
            let x0 = (off_x + c as f32 * tile_w_f).round() as usize;
            if x0 + tile_w_bins > max_x {
                continue;
            }

            let mx = (tile_w_bins / 6).max(2);
            let my = (tile_h_bins / 6).max(2);
            let x_start = x0 + mx;
            let x_end = (x0 + tile_w_bins).saturating_sub(mx);
            let y_start = y0 + my;
            let y_end = (y0 + tile_h_bins).saturating_sub(my);

            let mut total = 0u32;
            let mut sky_or_black = 0u32;
            lums_scratch.clear();
            top_colored.clear();

            for y in y_start..y_end {
                for x in x_start..x_end {
                    let p = px(pixels, stride, x, y);
                    total += 1;
                    if is_sky(p) || is_black(p) {
                        sky_or_black += 1;
                        continue;
                    }
                    lums_scratch.push(luma(p));
                    let sat = pixel_sat(p);
                    if sat >= 28 {
                        top_colored.push((sat, [p[0], p[1], p[2]]));
                    }
                }
            }

            if total == 0 || sky_or_black * 100 / total > 25 || lums_scratch.is_empty() {
                continue;
            }

            let mut colored_cell = None;
            if top_colored.len() >= 4 {
                top_colored.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                let mut votes: HashMap<Cell, u8> = HashMap::new();
                let top_k = (tile_w_bins / 8).clamp(5, 20);
                for &(_, rgb) in top_colored.iter().take(top_k) {
                    if let Some(cell) = classify_tile_rgb(rgb[0], rgb[1], rgb[2]) {
                        *votes.entry(cell).or_insert(0) += 1;
                    }
                }
                if let Some((&best_cell, &cnt)) = votes.iter().max_by_key(|(_, v)| **v) {
                    if cnt >= 2 {
                        colored_cell = Some(best_cell);
                    }
                }
            }

            lums_scratch.sort_unstable_by(|a, b| a.total_cmp(b));
            let p75 = lums_scratch[(lums_scratch.len() * 3) / 4];
            if matches!(colored_cell, Some(Cell::Number(1..=6))) {
                opened_lumas.push(p75);
            }
            raw_cells.push(RawCell {
                col: c,
                row: r,
                colored_cell,
                p75_luma: p75,
            });
        }
    }

    let unopened_threshold = if opened_lumas.len() >= 2 {
        opened_lumas.sort_unstable_by(|a, b| a.total_cmp(b));
        opened_lumas[opened_lumas.len() / 2] - 6.0
    } else {
        209.5
    };

    let mut board = WorldBoard::new();
    for rc in &raw_cells {
        let cell = match rc.colored_cell {
            Some(c) => c,
            None => {
                if rc.p75_luma < unopened_threshold {
                    Cell::Unknown
                } else {
                    Cell::Number(0)
                }
            }
        };
        board.set((rc.col as i32, rc.row as i32), cell);
    }

    let verdicts = board.solve(24);
    let mut result = Vec::with_capacity(verdicts.len() * 5);

    for (&(cx, cy), &verdict) in &verdicts {
        // Only covered tiles directly adjacent to a revealed number are ever
        // drawn; anything else (open tiles, flags, tiles 2+ away) is skipped.
        if !board.is_frontier_unknown((cx, cy)) {
            continue;
        }
        let x0 = off_x + cx as f32 * tile_w_f;
        let y0 = off_y + cy as f32 * tile_h_f;
        let code = match verdict {
            TileVerdict::Safe => -1.0f32,
            TileVerdict::Mine => 2.0f32,
            TileVerdict::Uncertain { mine_prob } => mine_prob.clamp(0.0, 1.0),
        };
        result.push(x0);
        result.push(y0);
        result.push(tile_w_f);
        result.push(tile_h_f);
        result.push(code);
    }

    result
}

#[inline]
fn luma(p: [u8; 4]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

#[inline]
fn pixel_sat(p: [u8; 4]) -> i32 {
    let max_c = p[0].max(p[1]).max(p[2]) as i32;
    let min_c = p[0].min(p[1]).min(p[2]) as i32;
    max_c - min_c
}

#[inline]
fn is_black(p: [u8; 4]) -> bool {
    p[0] < 20 && p[1] < 20 && p[2] < 20
}

#[inline]
fn is_sky(p: [u8; 4]) -> bool {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    b > r + 20 && b > g + 10 && b > 110 && r > 60 && r < 140
}
