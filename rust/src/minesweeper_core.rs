//! Core engine ringan (zero-dependency) untuk Infinite Minesweeper (Termux / Rust).

use std::collections::{HashMap, HashSet, VecDeque};

pub type Coord = (i32, i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cell {
    Unknown,
    Flag,
    Number(u8),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TileVerdict {
    Safe,
    Mine,
    Uncertain { mine_prob: f32 },
}

#[derive(Default)]
pub struct WorldBoard {
    cells: HashMap<Coord, Cell>,
}

#[allow(dead_code)]
impl WorldBoard {
    pub fn new() -> Self {
        Self {
            cells: HashMap::new(),
        }
    }

    pub fn set(&mut self, coord: Coord, cell: Cell) {
        self.cells.insert(coord, cell);
    }

    pub fn get(&self, coord: Coord) -> Option<Cell> {
        self.cells.get(&coord).copied()
    }

    pub fn coords(&self) -> impl Iterator<Item = Coord> + '_ {
        self.cells.keys().copied()
    }

    /// True only for covered (Unknown) tiles directly adjacent (8-neighborhood,
    /// the same adjacency a revealed number counts) to at least one revealed
    /// number 1..=8. Tiles two or more steps away from any number never qualify.
    pub fn is_frontier_unknown(&self, coord: Coord) -> bool {
        if self.get(coord) != Some(Cell::Unknown) {
            return false;
        }
        neighbors8(coord)
            .iter()
            .any(|&nb| matches!(self.get(nb), Some(Cell::Number(n)) if n >= 1))
    }

    /// Jalankan exact CSP + probability solver.
    /// Constraint yang rusak/tertutup avatar dilewati satu per satu tanpa membuang seluruh komponen.
    pub fn solve(&self, max_exact_vars: usize) -> HashMap<Coord, TileVerdict> {
        let mut verdicts: HashMap<Coord, TileVerdict> = HashMap::new();
        let mut known_safe: HashSet<Coord> = HashSet::new();
        let mut known_mine: HashSet<Coord> = HashSet::new();

        // 1) Fixpoint: aturan langsung (rem == 0 -> safe, rem == unknowns -> mine,
        //    termasuk Number(0)) plus aturan subset antar constraint
        //    (C1 subset C2: target2-target1 == |C2\C1| -> mine, == 0 -> safe).
        loop {
            let mut changed = false;

            let mut cons: Vec<(Vec<Coord>, i32)> = Vec::new();
            for (&coord, &cell) in &self.cells {
                let Cell::Number(target) = cell else { continue };
                let mut mines = 0i32;
                let mut unknowns = Vec::with_capacity(8);
                for nb in neighbors8(coord) {
                    if known_mine.contains(&nb) {
                        mines += 1;
                    } else if known_safe.contains(&nb) {
                        continue;
                    } else {
                        match self.cells.get(&nb) {
                            Some(Cell::Flag) => mines += 1,
                            Some(Cell::Unknown) => unknowns.push(nb),
                            _ => {}
                        }
                    }
                }
                if unknowns.is_empty() || mines > target as i32 {
                    continue;
                }
                cons.push((unknowns, target as i32 - mines));
            }

            for (unknowns, rem) in &cons {
                if *rem == 0 {
                    for &u in unknowns {
                        if known_safe.insert(u) {
                            verdicts.insert(u, TileVerdict::Safe);
                            changed = true;
                        }
                    }
                } else if *rem == unknowns.len() as i32 {
                    for &u in unknowns {
                        if known_mine.insert(u) {
                            verdicts.insert(u, TileVerdict::Mine);
                            changed = true;
                        }
                    }
                }
            }

            'subset: for i in 0..cons.len() {
                for j in 0..cons.len() {
                    if i == j {
                        continue;
                    }
                    let (a_vars, a_t) = &cons[i];
                    let (b_vars, b_t) = &cons[j];
                    if a_vars.len() >= b_vars.len() || !a_vars.iter().all(|v| b_vars.contains(v)) {
                        continue;
                    }
                    let d = b_t - a_t;
                    let mark_mine = d == (b_vars.len() - a_vars.len()) as i32;
                    let mark_safe = d == 0;
                    if !mark_mine && !mark_safe {
                        continue;
                    }
                    for &v in b_vars {
                        if a_vars.contains(&v) {
                            continue;
                        }
                        if mark_mine {
                            if known_mine.insert(v) {
                                verdicts.insert(v, TileVerdict::Mine);
                                changed = true;
                            }
                        } else if known_safe.insert(v) {
                            verdicts.insert(v, TileVerdict::Safe);
                            changed = true;
                        }
                    }
                    if changed {
                        break 'subset;
                    }
                }
            }

            if !changed {
                break;
            }
        }

        // 2) Kumpulkan constraint aktif yang tersisa di frontier.
        struct Constraint {
            vars: Vec<usize>,
            target: u8,
        }

        let mut var_to_idx: HashMap<Coord, usize> = HashMap::new();
        let mut idx_to_var: Vec<Coord> = Vec::new();
        let mut constraints: Vec<Constraint> = Vec::new();

        for (&coord, &cell) in &self.cells {
            let Cell::Number(target) = cell else { continue };
            if target == 0 {
                continue;
            }
            let mut mines = 0u8;
            let mut unknowns = Vec::with_capacity(8);

            for nb in neighbors8(coord) {
                if known_mine.contains(&nb) {
                    mines += 1;
                } else if known_safe.contains(&nb) {
                    continue;
                } else {
                    match self.cells.get(&nb) {
                        Some(Cell::Flag) => mines += 1,
                        Some(Cell::Unknown) => unknowns.push(nb),
                        _ => {}
                    }
                }
            }

            // Lewati constraint lokal yang tidak konsisten (misal angka tertutup avatar).
            if unknowns.is_empty() || mines > target || (target - mines) as usize > unknowns.len() {
                continue;
            }

            let mut vars = Vec::with_capacity(unknowns.len());
            for u in unknowns {
                let idx = *var_to_idx.entry(u).or_insert_with(|| {
                    let id = idx_to_var.len();
                    idx_to_var.push(u);
                    id
                });
                vars.push(idx);
            }

            constraints.push(Constraint {
                vars,
                target: target - mines,
            });
        }

        if idx_to_var.is_empty() {
            return verdicts;
        }

        // 3) Pecah frontier menjadi connected components untuk backtracking eksak.
        let mut var_constraints: Vec<Vec<usize>> = vec![Vec::new(); idx_to_var.len()];
        for (c_idx, c) in constraints.iter().enumerate() {
            for &v in &c.vars {
                var_constraints[v].push(c_idx);
            }
        }

        let mut visited_var = vec![false; idx_to_var.len()];
        for start_v in 0..idx_to_var.len() {
            if visited_var[start_v] {
                continue;
            }

            let mut comp_vars = Vec::new();
            let mut comp_cons_set = HashSet::new();
            let mut queue = VecDeque::new();
            visited_var[start_v] = true;
            queue.push_back(start_v);

            while let Some(v) = queue.pop_front() {
                comp_vars.push(v);
                for &c_idx in &var_constraints[v] {
                    if comp_cons_set.insert(c_idx) {
                        for &nv in &constraints[c_idx].vars {
                            if !visited_var[nv] {
                                visited_var[nv] = true;
                                queue.push_back(nv);
                            }
                        }
                    }
                }
            }

            let mut use_heuristic = comp_vars.len() > max_exact_vars;

            let mut local_map: HashMap<usize, usize> = HashMap::with_capacity(comp_vars.len());
            for (local_i, &global_v) in comp_vars.iter().enumerate() {
                local_map.insert(global_v, local_i);
            }

            let mut local_cons: Vec<(Vec<usize>, u8)> = Vec::with_capacity(comp_cons_set.len());
            let mut local_var_to_cons: Vec<Vec<usize>> = vec![Vec::new(); comp_vars.len()];
            for &c_idx in &comp_cons_set {
                let c = &constraints[c_idx];
                let mapped: Vec<usize> = c.vars.iter().map(|v| local_map[v]).collect();
                let lc_idx = local_cons.len();
                for &lv in &mapped {
                    local_var_to_cons[lv].push(lc_idx);
                }
                local_cons.push((mapped, c.target));
            }

            let n = comp_vars.len();
            let mut assign = vec![-1i8; n];
            let mut mine_hits = vec![0u64; n];
            let mut total_solutions = 0u64;

            // Backtracking eksak dengan node budget; kalau budget habis,
            // komponen ini jatuh ke heuristik agar waktu scan tetap terkendali.
            fn dfs(
                depth: usize,
                n: usize,
                assign: &mut [i8],
                local_cons: &[(Vec<usize>, u8)],
                local_var_to_cons: &[Vec<usize>],
                mine_hits: &mut [u64],
                total_solutions: &mut u64,
                budget: &mut u64,
            ) -> bool {
                if *budget == 0 {
                    return false;
                }
                *budget -= 1;
                if depth == n {
                    *total_solutions += 1;
                    for i in 0..n {
                        if assign[i] == 1 {
                            mine_hits[i] += 1;
                        }
                    }
                    return true;
                }

                for val in [0i8, 1i8] {
                    assign[depth] = val;
                    let mut valid = true;

                    for &c_idx in &local_var_to_cons[depth] {
                        let (vars, target) = &local_cons[c_idx];
                        let mut mines = 0u8;
                        let mut unset = 0u8;
                        for &v in vars {
                            match assign[v] {
                                1 => mines += 1,
                                -1 => unset += 1,
                                _ => {}
                            }
                        }
                        if mines > *target || mines + unset < *target {
                            valid = false;
                            break;
                        }
                    }

                    if valid && !dfs(depth + 1, n, assign, local_cons, local_var_to_cons, mine_hits, total_solutions, budget) {
                        return false;
                    }
                }
                assign[depth] = -1;
                true
            }

            if !use_heuristic {
                let mut budget = 2_000_000u64;
                use_heuristic = !dfs(
                    0,
                    n,
                    &mut assign,
                    &local_cons,
                    &local_var_to_cons,
                    &mut mine_hits,
                    &mut total_solutions,
                    &mut budget,
                );
            }

            if use_heuristic {
                for &v in &comp_vars {
                    let mut sum_ratio = 0.0f32;
                    let mut count = 0.0f32;
                    for &c_idx in &var_constraints[v] {
                        let c = &constraints[c_idx];
                        sum_ratio += c.target as f32 / c.vars.len() as f32;
                        count += 1.0;
                    }
                    let prob = if count > 0.0 {
                        (sum_ratio / count).clamp(0.01, 0.99)
                    } else {
                        0.5
                    };
                    verdicts.insert(idx_to_var[v], TileVerdict::Uncertain { mine_prob: prob });
                }
                continue;
            }

            if total_solutions > 0 {
                for (local_i, &global_v) in comp_vars.iter().enumerate() {
                    let coord = idx_to_var[global_v];
                    let hits = mine_hits[local_i];
                    let verdict = if hits == 0 {
                        TileVerdict::Safe
                    } else if hits == total_solutions {
                        TileVerdict::Mine
                    } else {
                        TileVerdict::Uncertain {
                            mine_prob: hits as f32 / total_solutions as f32,
                        }
                    };
                    verdicts.insert(coord, verdict);
                }
            }
        }

        verdicts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontier_only_covers_unknown_tiles_adjacent_to_numbers() {
        let mut b = WorldBoard::new();
        b.set((1, 1), Cell::Number(2));
        b.set((0, 0), Cell::Unknown); // adjacent (diagonal counts, like the number itself)
        b.set((2, 2), Cell::Unknown); // adjacent
        b.set((3, 3), Cell::Unknown); // two steps away from the number -> not frontier
        b.set((0, 1), Cell::Number(0)); // revealed blank is not a constraint
        b.set((5, 5), Cell::Unknown); // isolated unknown -> not frontier
        b.set((9, 9), Cell::Flag);

        assert!(b.is_frontier_unknown((0, 0)));
        assert!(b.is_frontier_unknown((2, 2)));
        assert!(!b.is_frontier_unknown((3, 3)));
        assert!(!b.is_frontier_unknown((5, 5)));
        assert!(!b.is_frontier_unknown((1, 1)));
        assert!(!b.is_frontier_unknown((0, 1)));
        assert!(!b.is_frontier_unknown((9, 9)));

        let verdicts = b.solve(24);
        assert!(!verdicts.is_empty());
        assert!(verdicts.keys().all(|&c| b.is_frontier_unknown(c)));
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
    }

    /// solve() harus sama persis dengan enumerasi brute-force pada board acak
    /// yang konsisten (dibangkitkan dari penempatan mine acak).
    #[test]
    fn solve_matches_brute_force_on_random_boards() {
        let mut rng = Rng(0x12345678);
        let (w, h) = (4i32, 4i32);
        for trial in 0..300 {
            let mut mines = vec![false; (w * h) as usize];
            for m in mines.iter_mut() {
                *m = rng.next() % 100 < 25;
            }
            let num = |x: i32, y: i32| -> i32 {
                let mut c = 0;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let (nx, ny) = (x + dx, y + dy);
                        if nx >= 0 && nx < w && ny >= 0 && ny < h && mines[(ny * w + nx) as usize] {
                            c += 1;
                        }
                    }
                }
                c
            };
            let mut b = WorldBoard::new();
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    let r = rng.next() % 100;
                    if mines[i] {
                        b.set((x, y), if r < 50 { Cell::Flag } else { Cell::Unknown });
                    } else {
                        b.set((x, y), if r < 50 { Cell::Number(num(x, y) as u8) } else { Cell::Unknown });
                    }
                }
            }

            let mut var_list: Vec<Coord> = Vec::new();
            let mut cons: Vec<(Vec<usize>, i32)> = Vec::new();
            for y in 0..h {
                for x in 0..w {
                    if let Some(Cell::Number(n)) = b.get((x, y)) {
                        let mut flags = 0i32;
                        let mut unk = Vec::new();
                        for dx in -1..=1 {
                            for dy in -1..=1 {
                                if dx == 0 && dy == 0 {
                                    continue;
                                }
                                match b.get((x + dx, y + dy)) {
                                    Some(Cell::Flag) => flags += 1,
                                    Some(Cell::Unknown) => unk.push((x + dx, y + dy)),
                                    _ => {}
                                }
                            }
                        }
                        let t = n as i32 - flags;
                        if t < 0 || unk.is_empty() {
                            continue;
                        }
                        let mut idxs = Vec::new();
                        for u in unk {
                            if !var_list.contains(&u) {
                                var_list.push(u);
                            }
                            idxs.push(var_list.iter().position(|v| *v == u).unwrap());
                        }
                        cons.push((idxs, t));
                    }
                }
            }
            let k = var_list.len();
            if k > 16 || cons.is_empty() {
                continue;
            }
            let mut hits = vec![0u64; k];
            let mut total = 0u64;
            for mask in 0..(1u64 << k) {
                let ok = cons.iter().all(|(vars, t)| {
                    vars.iter().filter(|&&v| (mask >> v) & 1 == 1).count() as i32 == *t
                });
                if ok {
                    total += 1;
                    for v in 0..k {
                        if (mask >> v) & 1 == 1 {
                            hits[v] += 1;
                        }
                    }
                }
            }
            if total == 0 {
                continue;
            }

            let verdicts = b.solve(30);
            assert_eq!(verdicts.len(), var_list.len(), "trial {trial}");
            for (v, &coord) in var_list.iter().enumerate() {
                let expected = if hits[v] == 0 {
                    TileVerdict::Safe
                } else if hits[v] == total {
                    TileVerdict::Mine
                } else {
                    TileVerdict::Uncertain {
                        mine_prob: hits[v] as f32 / total as f32,
                    }
                };
                match (verdicts.get(&coord), expected) {
                    (Some(TileVerdict::Safe), TileVerdict::Safe)
                    | (Some(TileVerdict::Mine), TileVerdict::Mine) => {}
                    (Some(TileVerdict::Uncertain { mine_prob: p1 }), TileVerdict::Uncertain { mine_prob: p2 }) => {
                        assert!((p1 - p2).abs() < 1e-6, "trial {trial} coord {coord:?} prob {p1} vs {p2}")
                    }
                    (got, exp) => panic!("trial {trial} coord {coord:?} got {got:?} expected {exp:?}"),
                }
            }
        }
    }
}

#[inline]
fn neighbors8((x, z): Coord) -> [Coord; 8] {
    [
        (x - 1, z - 1),
        (x, z - 1),
        (x + 1, z - 1),
        (x - 1, z),
        (x + 1, z),
        (x - 1, z + 1),
        (x, z + 1),
        (x + 1, z + 1),
    ]
}

/// Autokorelasi 1D anti-harmonik dengan interpolasi sub-piksel `f32`.
pub fn estimate_grid_period_f32(
    edge_profile: &[f32],
    min_tile_px: usize,
    max_tile_px: usize,
) -> Option<f32> {
    if edge_profile.len() <= max_tile_px + 8 || min_tile_px >= max_tile_px {
        return None;
    }

    let mean = edge_profile.iter().sum::<f32>() / edge_profile.len() as f32;
    let centered: Vec<f32> = edge_profile.iter().map(|&v| v - mean).collect();

    let mut scores = vec![f32::NEG_INFINITY; max_tile_px + 1];
    let mut best_p = min_tile_px;
    let mut best_s = f32::NEG_INFINITY;

    for period in min_tile_px..=max_tile_px {
        let len = centered.len() - period;
        let mut score = 0.0f32;
        for i in 0..len {
            score += centered[i] * centered[i + period];
        }
        score /= len as f32;
        scores[period] = score;
        if score > best_s {
            best_s = score;
            best_p = period;
        }
    }

    for div in [3usize, 2usize] {
        let cand = best_p / div;
        if cand >= min_tile_px {
            let lo = cand.saturating_sub(2).max(min_tile_px);
            let hi = (cand + 2).min(max_tile_px);
            let mut local_p = lo;
            let mut local_s = scores[lo];
            for p in (lo + 1)..=hi {
                if scores[p] > local_s {
                    local_s = scores[p];
                    local_p = p;
                }
            }
            if local_s > 0.0 && local_s >= best_s * 0.78 {
                best_p = local_p;
                break;
            }
        }
    }

    if best_p > min_tile_px && best_p < max_tile_px {
        let s_l = scores[best_p - 1];
        let s_c = scores[best_p];
        let s_r = scores[best_p + 1];
        let denom = s_l - 2.0 * s_c + s_r;
        if denom.abs() > 1e-6 {
            let delta = (0.5 * (s_l - s_r) / denom).clamp(-0.5, 0.5);
            return Some(best_p as f32 + delta);
        }
    }

    Some(best_p as f32)
}

/// Klasifikasi warna piksel terkalibrasi dari screenshot Roblox Minesweeper World.
pub fn classify_tile_rgb(r: u8, g: u8, b: u8) -> Option<Cell> {
    let rf = r as i32;
    let gf = g as i32;
    let bf = b as i32;

    if rf > gf && gf > bf && (rf - bf) >= 30 && (gf - bf) >= 14 {
        return Some(Cell::Flag);
    }
    if gf > rf + 18 && gf > bf + 12 {
        return Some(Cell::Number(2));
    }
    if gf > rf + 22 && bf > rf + 22 && (gf - bf).abs() <= 22 {
        return Some(Cell::Number(6));
    }
    if rf > gf + 30 && rf > bf + 30 {
        return Some(if rf >= 152 {
            Cell::Number(3)
        } else {
            Cell::Number(5)
        });
    }
    if bf > rf + 24 && bf > gf + 10 {
        return Some(if bf >= 135 || gf >= 78 {
            Cell::Number(1)
        } else {
            Cell::Number(4)
        });
    }

    None
}
