//! Generated levels for after the classic sequence.
//!
//! Solvable by construction: start from the solved position (every box on a goal) and
//! scatter the boxes with *pulls* — the exact inverse of a push. Replaying the pulls
//! backward is a solution, and `generate` replays it through the real rules
//! (`Game::apply`) before returning, so a level that isn't provably solvable can never
//! leave this module. Uses its own PRNG, never quad-rand.

use crate::game::{Dir, Game, Level, step};
use crate::solver::{expand_pushes, opposite};

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0xD1B5_4A32_D192_ED03)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `lo..=hi`.
    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + (self.next_u64() % (hi - lo + 1) as u64) as usize
    }
    pub fn chance(&mut self, p: f32) -> bool {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32 > 1.0 - p
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GenParams {
    /// Interior size (without the outer wall).
    pub w: usize,
    pub h: usize,
    pub boxes: usize,
}

/// Difficulty for the `k`-th generated level (0-based): rooms and box counts grow,
/// then hold at the largest board that still fits the canvas comfortably.
pub fn params_for(k: u32) -> GenParams {
    let k = k as usize;
    GenParams {
        w: (9 + k / 2).min(26),
        h: (7 + k / 3).min(16),
        boxes: (4 + k / 3).min(14),
    }
}

/// A generated level plus its certificate solution (forward moves).
pub struct Generated {
    pub level: Level,
    pub solution: Vec<Dir>,
}

pub fn generate(seed: u64, p: GenParams) -> Generated {
    let mut rng = Rng::new(seed);
    loop {
        if let Some(g) = attempt(&mut rng, p) {
            return g;
        }
    }
}

fn attempt(rng: &mut Rng, p: GenParams) -> Option<Generated> {
    let (w, h) = (p.w + 2, p.h + 2);
    let floor = carve_room(rng, p.w, p.h);
    let cells: Vec<usize> = (0..w * h).filter(|&i| floor[i]).collect();
    if cells.len() < p.boxes * 5 + 6 {
        return None;
    }
    let goals = pick_goals(rng, w, &floor, p.boxes);
    let wall: Vec<bool> = floor.iter().map(|&f| !f).collect();

    // Reverse play from the solved position.
    let mut boxes = goals.clone();
    let mut has_box = vec![false; w * h];
    for &b in &boxes {
        has_box[b] = true;
    }
    let free: Vec<usize> = cells.iter().copied().filter(|&c| !has_box[c]).collect();
    let mut player = free[rng.range(0, free.len() - 1)];

    let steps = p.boxes * 40 + 40;
    // (box index, cell before pull, dir) — forward push replays as (cell after, -dir).
    let mut pulls: Vec<(usize, usize, Dir)> = Vec::new();
    let mut switches = 0usize;
    let mut best = (score(w, &boxes, &goals), 0usize, player);
    let mut last: Option<(usize, Dir)> = None;
    let mut reach = vec![false; w * h];
    for _ in 0..steps {
        flood(w, &wall, &has_box, player, &mut reach);
        let mut cand: Vec<(usize, Dir)> = Vec::new();
        for (bi, &b) in boxes.iter().enumerate() {
            for d in Dir::ALL {
                let t = step(w, b, d);
                let beyond = step(w, t, d);
                if reach[t] && !wall[beyond] && !has_box[beyond] {
                    cand.push((bi, d));
                }
            }
        }
        if cand.is_empty() {
            break;
        }
        // Keep pulling the same box the same way most of the time: long runs make
        // boxes travel instead of jittering around their goals.
        let pick = match last {
            Some(l) if cand.contains(&l) && rng.chance(0.55) => l,
            _ => cand[rng.range(0, cand.len() - 1)],
        };
        let (bi, d) = pick;
        if last.is_some_and(|(lb, _)| lb != bi) {
            switches += 1;
        }
        let b = boxes[bi];
        let t = step(w, b, d);
        has_box[b] = false;
        has_box[t] = true;
        boxes[bi] = t;
        player = step(w, t, d);
        pulls.push((bi, b, d));
        last = Some(pick);
        let s = score(w, &boxes, &goals) + 2 * switches;
        if s > best.0 {
            best = (s, pulls.len(), player);
        }
    }
    let (_, n, player) = best;
    pulls.truncate(n);
    let start: Vec<usize> = {
        let mut bx = goals.clone();
        for &(bi, b, d) in &pulls {
            debug_assert_eq!(bx[bi], b);
            bx[bi] = step(w, b, d);
        }
        bx
    };
    let mut goal = vec![false; w * h];
    for &g in &goals {
        goal[g] = true;
    }
    let off_goal = start.iter().filter(|&&b| !goal[b]).count();
    if off_goal * 4 < p.boxes * 3 {
        return None;
    }
    let level = Level::from_parts(w, h, wall, goal, start, player);
    if !level.fixed.is_empty() || level.boxes.len() != p.boxes {
        return None;
    }
    let pushes: Vec<(usize, Dir)> = pulls
        .iter()
        .rev()
        .map(|&(_, b, d)| (step(w, b, d), opposite(d)))
        .collect();
    let solution = expand_pushes(&level, &pushes);
    // Certificate check through the real rules.
    let mut g = Game::new(level.clone());
    for &m in &solution {
        g.apply(m)?;
    }
    if !g.is_solved() {
        return None;
    }
    Some(Generated { level, solution })
}

/// How scattered the boxes are: distance from the goals they started on, with a bonus
/// per box off any goal.
fn score(w: usize, boxes: &[usize], goals: &[usize]) -> usize {
    let mut s = 0;
    for (b, g) in boxes.iter().zip(goals) {
        let (bx, by) = ((b % w) as isize, (b / w) as isize);
        let (gx, gy) = ((g % w) as isize, (g / w) as isize);
        s += ((bx - gx).abs() + (by - gy).abs()) as usize;
        if !goals.contains(b) {
            s += 4;
        }
    }
    s
}

fn flood(w: usize, wall: &[bool], has_box: &[bool], from: usize, out: &mut [bool]) {
    out.iter_mut().for_each(|r| *r = false);
    let mut stack = vec![from];
    out[from] = true;
    while let Some(c) = stack.pop() {
        for d in Dir::ALL {
            let n = step(w, c, d);
            if !out[n] && !wall[n] && !has_box[n] {
                out[n] = true;
                stack.push(n);
            }
        }
    }
}

/// Floor mask (padded size) built from overlapping rectangles plus a few pillars,
/// pruned of dead-end nubs and reduced to one connected component.
fn carve_room(rng: &mut Rng, iw: usize, ih: usize) -> Vec<bool> {
    let (w, h) = (iw + 2, ih + 2);
    let mut floor = vec![false; w * h];
    let target = iw * ih * 9 / 20;
    let mut count = 0;
    let mut first = true;
    let mut guard = 0;
    while count < target && guard < 400 {
        guard += 1;
        // Mostly corridor-ish strips (one side 1-2 wide) with the odd small room:
        // tight floor is what makes boxes get in each other's way.
        let (a, b) = (rng.range(1, 2), rng.range(2, 5));
        let (rw, rh) = if rng.chance(0.5) { (a, b) } else { (b, a) };
        let (rw, rh) = if rng.chance(0.25) { (3, 3) } else { (rw, rh) };
        let (rw, rh) = (rw.min(iw), rh.min(ih));
        let x0 = rng.range(1, iw - rw + 1);
        let y0 = rng.range(1, ih - rh + 1);
        // After the first, a rectangle must touch existing floor (keeps one blob).
        if !first {
            let mut touches = false;
            for y in y0..y0 + rh {
                for x in x0..x0 + rw {
                    let i = y * w + x;
                    if floor[i] || floor[i - 1] || floor[i + 1] || floor[i - w] || floor[i + w] {
                        touches = true;
                    }
                }
            }
            if !touches {
                continue;
            }
        }
        first = false;
        for y in y0..y0 + rh {
            for x in x0..x0 + rw {
                if !floor[y * w + x] {
                    floor[y * w + x] = true;
                    count += 1;
                }
            }
        }
    }
    // Pillars: single interior walls that leave the floor connected.
    let pillars = iw * ih / 30;
    for _ in 0..pillars * 3 {
        let x = rng.range(2, iw - 1);
        let y = rng.range(2, ih - 1);
        let i = y * w + x;
        if !floor[i] {
            continue;
        }
        floor[i] = false;
        if !connected(w, &floor) {
            floor[i] = true;
        }
    }
    // Prune dead-end nubs (floor with three or four wall neighbours).
    loop {
        let mut changed = false;
        for i in 0..w * h {
            if floor[i] {
                let walls = [i - 1, i + 1, i - w, i + w]
                    .iter()
                    .filter(|&&n| !floor[n])
                    .count();
                if walls >= 3 {
                    floor[i] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    keep_largest(w, &mut floor);
    floor
}

fn components(w: usize, floor: &[bool]) -> Vec<Vec<usize>> {
    let mut seen = vec![false; floor.len()];
    let mut out = Vec::new();
    for s in 0..floor.len() {
        if !floor[s] || seen[s] {
            continue;
        }
        let mut comp = vec![s];
        seen[s] = true;
        let mut i = 0;
        while i < comp.len() {
            let c = comp[i];
            i += 1;
            for n in [c - 1, c + 1, c - w, c + w] {
                if floor[n] && !seen[n] {
                    seen[n] = true;
                    comp.push(n);
                }
            }
        }
        out.push(comp);
    }
    out
}

fn connected(w: usize, floor: &[bool]) -> bool {
    components(w, floor).len() <= 1
}

fn keep_largest(w: usize, floor: &mut [bool]) {
    let comps = components(w, floor);
    if let Some(big) = comps.iter().max_by_key(|c| c.len()) {
        let keep: std::collections::HashSet<usize> = big.iter().copied().collect();
        for (i, f) in floor.iter_mut().enumerate() {
            *f = *f && keep.contains(&i);
        }
    }
}

/// Goals: usually a compact cluster grown from a random seed cell (a classic "goal
/// room"), sometimes scattered.
fn pick_goals(rng: &mut Rng, w: usize, floor: &[bool], n: usize) -> Vec<usize> {
    let cells: Vec<usize> = (0..floor.len()).filter(|&i| floor[i]).collect();
    let mut goals: Vec<usize> = Vec::new();
    if rng.chance(0.7) {
        let seed = cells[rng.range(0, cells.len() - 1)];
        goals.push(seed);
        while goals.len() < n {
            let mut frontier: Vec<usize> = Vec::new();
            for &g in &goals {
                for c in [g - 1, g + 1, g - w, g + w] {
                    if floor[c] && !goals.contains(&c) && !frontier.contains(&c) {
                        frontier.push(c);
                    }
                }
            }
            if frontier.is_empty() {
                break;
            }
            goals.push(frontier[rng.range(0, frontier.len() - 1)]);
        }
    }
    while goals.len() < n {
        let c = cells[rng.range(0, cells.len() - 1)];
        if !goals.contains(&c) {
            goals.push(c);
        }
    }
    goals
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_levels_carry_a_valid_solution() {
        for k in [0u32, 5, 15, 30, 60] {
            for seed in 0..20u64 {
                let g = generate(seed * 7919 + k as u64, params_for(k));
                let mut game = Game::new(g.level.clone());
                for &m in &g.solution {
                    game.apply(m).expect("legal");
                }
                assert!(game.is_solved(), "k={k} seed={seed}");
                assert_eq!(g.level.box_count(), params_for(k).boxes);
            }
        }
    }
}
