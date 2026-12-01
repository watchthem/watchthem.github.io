//! Push-level best-first search, run incrementally (a slice of expansions per frame) so
//! the window keeps animating while the bot "thinks".
//!
//! A state is the box set plus the player's *region* (normalized to the smallest
//! reachable cell), so walking is free and only pushes branch. Two searches run side by
//! side (`Solver`): forward (pushes from the start toward the goals) and reverse (pulls
//! from the solved position back toward the start). Goal-packing puzzles that blow up
//! forward — the order boxes must fill a cramped goal area — are usually easy backward,
//! and vice versa. The two share state hashing, so a state reached by both is also a
//! solution (they meet in the middle). Pruning: dead squares, freeze deadlocks (forward
//! only), and an assignment heuristic that also rejects states with no box→target
//! matching.
//! Never draws from quad-rand.

use crate::game::{Dir, Level, step};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

const UNREACHABLE: u16 = u16::MAX;

pub fn opposite(d: Dir) -> Dir {
    match d {
        Dir::Up => Dir::Down,
        Dir::Down => Dir::Up,
        Dir::Left => Dir::Right,
        Dir::Right => Dir::Left,
    }
}

fn splitmix(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Static per-level, per-direction tables.
struct Prep {
    w: usize,
    wall: Vec<bool>,
    goal: Vec<bool>,
    rev: bool,
    /// No box on this cell can ever reach any target.
    dead: Vec<bool>,
    /// `dist[t][c]`: moves to bring a lone box from `c` to target `t`.
    dist: Vec<Vec<u16>>,
    zob: Vec<u64>,
    zob_player: Vec<u64>,
}

impl Prep {
    fn new(level: &Level, rev: bool) -> Prep {
        let n = level.w * level.h;
        let w = level.w;
        let wall = &level.wall;
        // Forward: boxes head for the goals. Reverse: back to the start cells.
        let targets: Vec<usize> = if rev {
            level.boxes.clone()
        } else {
            (0..n).filter(|&i| level.goal[i]).collect()
        };
        let mut dist = Vec::with_capacity(targets.len());
        for &t in &targets {
            let mut d = vec![UNREACHABLE; n];
            d[t] = 0;
            let mut q = std::collections::VecDeque::from([t]);
            while let Some(y) = q.pop_front() {
                for dir in Dir::ALL {
                    // The box reached `y` from `x` moving in `dir`.
                    let x = step(w, y, opposite(dir));
                    if wall[x] || d[x] != UNREACHABLE {
                        continue;
                    }
                    // Forward push: player behind `x`. Reverse pull: player ends past `y`.
                    let p = if rev {
                        step(w, y, dir)
                    } else {
                        step(w, x, opposite(dir))
                    };
                    if wall[p] {
                        continue;
                    }
                    d[x] = d[y] + 1;
                    q.push_back(x);
                }
            }
            dist.push(d);
        }
        let dead = (0..n)
            .map(|c| wall[c] || dist.iter().all(|d| d[c] == UNREACHABLE))
            .collect();
        let mut s = 0x005E_ED0F_B0E5_u64;
        let zob = (0..n).map(|_| splitmix(&mut s)).collect();
        let zob_player = (0..n).map(|_| splitmix(&mut s)).collect();
        Prep {
            w,
            wall: wall.clone(),
            goal: level.goal.clone(),
            rev,
            dead,
            dist,
            zob,
            zob_player,
        }
    }

    /// Min-cost box→target assignment (Hungarian, O(n³)) over lone-box distances: an
    /// admissible lower bound on remaining pushes. `None` when no assignment gives every
    /// box a target it can still reach — a deadlock.
    fn heuristic(&self, boxes: &[u16], hs: &mut Hungarian) -> Option<u32> {
        let n = boxes.len();
        hs.cost.clear();
        for &b in boxes {
            for d in &self.dist {
                let v = d[b as usize];
                hs.cost
                    .push(if v == UNREACHABLE { INF_COST } else { v as i32 });
            }
        }
        let total = hs.solve(n);
        if total >= INF_COST {
            None
        } else {
            Some(total as u32)
        }
    }
}

const INF_COST: i32 = 100_000;

/// Scratch buffers for the assignment (e-maxx formulation, 1-indexed).
#[derive(Default)]
pub struct Hungarian {
    cost: Vec<i32>,
    u: Vec<i32>,
    v: Vec<i32>,
    p: Vec<usize>,
    way: Vec<usize>,
    minv: Vec<i32>,
    used: Vec<bool>,
}

impl Hungarian {
    fn solve(&mut self, n: usize) -> i32 {
        let big = i32::MAX / 4;
        self.u.clear();
        self.u.resize(n + 1, 0);
        self.v.clear();
        self.v.resize(n + 1, 0);
        self.p.clear();
        self.p.resize(n + 1, 0);
        self.way.clear();
        self.way.resize(n + 1, 0);
        for i in 1..=n {
            self.p[0] = i;
            let mut j0 = 0;
            self.minv.clear();
            self.minv.resize(n + 1, big);
            self.used.clear();
            self.used.resize(n + 1, false);
            loop {
                self.used[j0] = true;
                let i0 = self.p[j0];
                let mut delta = big;
                let mut j1 = 0;
                for j in 1..=n {
                    if !self.used[j] {
                        let cur = self.cost[(i0 - 1) * n + (j - 1)] - self.u[i0] - self.v[j];
                        if cur < self.minv[j] {
                            self.minv[j] = cur;
                            self.way[j] = j0;
                        }
                        if self.minv[j] < delta {
                            delta = self.minv[j];
                            j1 = j;
                        }
                    }
                }
                for j in 0..=n {
                    if self.used[j] {
                        self.u[self.p[j]] += delta;
                        self.v[j] -= delta;
                    } else {
                        self.minv[j] -= delta;
                    }
                }
                j0 = j1;
                if self.p[j0] == 0 {
                    break;
                }
            }
            loop {
                let j1 = self.way[j0];
                self.p[j0] = self.p[j1];
                j0 = j1;
                if j0 == 0 {
                    break;
                }
            }
        }
        (1..=n)
            .map(|j| self.cost[(self.p[j] - 1) * n + (j - 1)])
            .sum()
    }
}

#[derive(Clone, Copy)]
struct Node {
    parent: u32,
    /// Actual player cell after the move that made this node (any region cell for a root).
    player: u16,
    g: u32,
    h: u32,
    /// Box cell before the move, and its direction (unused for roots).
    from: u16,
    dir: u8,
    box_hash: u64,
}

enum Outcome {
    /// Box moves along the winning line, root first.
    Found(u32),
    Exhausted,
}

/// One direction's search.
struct Search {
    prep: Prep,
    /// Reverse only: the start cell the final region must contain.
    goal_player: usize,
    nb: usize,
    arena: Vec<u16>,
    nodes: Vec<Node>,
    open: BinaryHeap<Reverse<u64>>,
    /// State hash → node index (`u32::MAX`: seen but pruned). Shared hashing with the
    /// other direction, so a hit there is a meeting point.
    seen: HashMap<u64, u32>,
    /// Nodes added since the last meet check.
    fresh: Vec<(u64, u32)>,
    weight: u32,
    max_nodes: usize,
    best: u32,
    occ: Vec<u8>,
    mark: Vec<u32>,
    stamp: u32,
    queue: Vec<usize>,
    hung: Hungarian,
    done: Option<Outcome>,
}

impl Search {
    fn new(level: &Level, rev: bool, max_nodes: usize, weight: u32) -> Search {
        let prep = Prep::new(level, rev);
        let n = level.w * level.h;
        let mut s = Search {
            goal_player: level.player,
            nb: level.boxes.len(),
            arena: Vec::new(),
            nodes: Vec::new(),
            open: BinaryHeap::new(),
            seen: HashMap::new(),
            fresh: Vec::new(),
            weight,
            max_nodes,
            best: 0,
            occ: vec![0; n],
            mark: vec![0; n],
            stamp: 0,
            queue: Vec::with_capacity(n),
            hung: Hungarian::default(),
            done: None,
            prep,
        };
        let boxes: Vec<u16> = if rev {
            (0..n)
                .filter(|&i| level.goal[i])
                .map(|i| i as u16)
                .collect()
        } else {
            level.boxes.iter().map(|&b| b as u16).collect()
        };
        let Some(h) = s.prep.heuristic(&boxes, &mut s.hung) else {
            s.done = Some(Outcome::Exhausted);
            return s;
        };
        let box_hash = boxes.iter().fold(0, |a, &b| a ^ s.prep.zob[b as usize]);
        for &b in &boxes {
            s.occ[b as usize] = 1;
        }
        // Forward: one root. Reverse: one root per free region of the solved position
        // (the player may finish anywhere).
        let starts: Vec<usize> = if rev {
            (0..n)
                .filter(|&c| level.inside[c] && s.occ[c] == 0)
                .collect()
        } else {
            vec![level.player]
        };
        let mut covered = vec![false; n];
        for p in starts {
            if covered[p] {
                continue;
            }
            let norm = s.reach(p);
            for &c in &s.queue {
                covered[c] = true;
            }
            let hash = box_hash ^ s.prep.zob_player[norm];
            if s.seen.contains_key(&hash) {
                continue;
            }
            let idx = s.nodes.len() as u32;
            s.seen.insert(hash, idx);
            s.fresh.push((hash, idx));
            s.arena.extend_from_slice(&boxes);
            s.nodes.push(Node {
                parent: u32::MAX,
                player: p as u16,
                g: 0,
                h,
                from: 0,
                dir: 0,
                box_hash,
            });
            s.open.push(Reverse(s.key(idx)));
        }
        s
    }

    fn key(&self, idx: u32) -> u64 {
        let nd = &self.nodes[idx as usize];
        let f = nd.g + self.weight * nd.h;
        // f: 22 bits | h: 16 bits | node index: 26 bits (max_nodes is far below 2^26).
        let f = f.min((1 << 22) - 1) as u64;
        let h = nd.h.min((1 << 16) - 1) as u64;
        (f << 42) | (h << 26) | idx as u64
    }

    fn fill_occ(&mut self, idx: u32) {
        self.occ.iter_mut().for_each(|o| *o = 0);
        let s = idx as usize * self.nb;
        for i in 0..self.nb {
            self.occ[self.arena[s + i] as usize] = 1;
        }
    }

    /// Floods the player's region from `from` given `occ` (fresh stamp in `mark`, cells
    /// in `queue`); returns the smallest reachable cell.
    fn reach(&mut self, from: usize) -> usize {
        self.stamp += 1;
        let st = self.stamp;
        let w = self.prep.w;
        self.queue.clear();
        self.queue.push(from);
        self.mark[from] = st;
        let mut min = from;
        let mut qi = 0;
        while qi < self.queue.len() {
            let c = self.queue[qi];
            qi += 1;
            for d in Dir::ALL {
                let n = step(w, c, d);
                if self.mark[n] != st && !self.prep.wall[n] && self.occ[n] == 0 {
                    self.mark[n] = st;
                    min = min.min(n);
                    self.queue.push(n);
                }
            }
        }
        min
    }

    /// Freeze deadlock rooted at the box on `c` (occ: 1 = box, 2 = box treated as wall).
    /// Returns `(frozen, frozen and some frozen box is off-goal)`.
    fn freeze(&mut self, c: usize) -> (bool, bool) {
        self.occ[c] = 2;
        let mut off = false;
        let h = self.axis_blocked(c, Dir::Left, Dir::Right, &mut off);
        let v = h && self.axis_blocked(c, Dir::Up, Dir::Down, &mut off);
        self.occ[c] = 1;
        let frozen = h && v;
        (frozen, frozen && (off || !self.prep.goal[c]))
    }

    fn axis_blocked(&mut self, c: usize, d1: Dir, d2: Dir, off: &mut bool) -> bool {
        let w = self.prep.w;
        let a = step(w, c, d1);
        let b = step(w, c, d2);
        let p = &self.prep;
        if p.wall[a] || p.wall[b] || self.occ[a] == 2 || self.occ[b] == 2 {
            return true;
        }
        if p.dead[a] && p.dead[b] {
            return true;
        }
        for n in [a, b] {
            if self.occ[n] == 1 {
                let (f, o) = self.freeze(n);
                if f {
                    *off |= o;
                    return true;
                }
            }
        }
        false
    }

    fn run(&mut self, expansions: usize) {
        if self.done.is_some() {
            return;
        }
        let w = self.prep.w;
        let rev = self.prep.rev;
        let mut pushes: Vec<(usize, usize, Dir)> = Vec::new();
        let mut parent_boxes: Vec<u16> = Vec::new();
        for _ in 0..expansions {
            let Some(Reverse(key)) = self.open.pop() else {
                self.done = Some(Outcome::Exhausted);
                return;
            };
            let idx = (key & ((1 << 26) - 1)) as u32;
            self.fill_occ(idx);
            let node = self.nodes[idx as usize];
            self.reach(node.player as usize);
            let rs = self.stamp;
            parent_boxes.clear();
            let s = idx as usize * self.nb;
            parent_boxes.extend_from_slice(&self.arena[s..s + self.nb]);
            // (box index, new box cell, dir); reach marks are overwritten by child floods.
            pushes.clear();
            for (bi, &b) in parent_boxes.iter().enumerate() {
                let b = b as usize;
                for d in Dir::ALL {
                    let t = step(w, b, d);
                    let free = |c: usize| !self.prep.wall[c] && self.occ[c] == 0;
                    let ok = if rev {
                        // Pull: player on `t`, steps on to `t+d`.
                        self.mark[t] == rs && free(step(w, t, d))
                    } else {
                        self.mark[step(w, b, opposite(d))] == rs && free(t)
                    };
                    if ok && !self.prep.dead[t] {
                        pushes.push((bi, t, d));
                    }
                }
            }
            for &(bi, t, d) in &pushes {
                let b = parent_boxes[bi] as usize;
                self.occ[b] = 0;
                self.occ[t] = 1;
                if !rev && self.freeze(t).1 {
                    self.occ[t] = 0;
                    self.occ[b] = 1;
                    continue;
                }
                let player = if rev { step(w, t, d) } else { b };
                let box_hash = node.box_hash ^ self.prep.zob[b] ^ self.prep.zob[t];
                let norm = self.reach(player);
                let has_goal_player = self.mark[self.goal_player] == self.stamp;
                self.occ[t] = 0;
                self.occ[b] = 1;
                let hash = box_hash ^ self.prep.zob_player[norm];
                if self.seen.contains_key(&hash) {
                    continue;
                }
                let mut child = parent_boxes.clone();
                child[bi] = t as u16;
                child.sort_unstable();
                let Some(h) = self.prep.heuristic(&child, &mut self.hung) else {
                    self.seen.insert(hash, u32::MAX);
                    continue;
                };
                let cidx = self.nodes.len() as u32;
                self.seen.insert(hash, cidx);
                self.fresh.push((hash, cidx));
                self.arena.extend_from_slice(&child);
                self.nodes.push(Node {
                    parent: idx,
                    player: player as u16,
                    g: node.g + 1,
                    h,
                    from: b as u16,
                    dir: d as u8,
                    box_hash,
                });
                let best = &self.nodes[self.best as usize];
                if h < best.h || (h == best.h && node.g + 1 < best.g) {
                    self.best = cidx;
                }
                if h == 0 && (!rev || has_goal_player) {
                    self.done = Some(Outcome::Found(cidx));
                    return;
                }
                self.open.push(Reverse(self.key(cidx)));
            }
            if self.nodes.len() >= self.max_nodes {
                self.done = Some(Outcome::Exhausted);
                return;
            }
        }
    }

    /// Box moves (cell before, dir) as *forward pushes*, in play order, for the line
    /// ending at `idx`.
    fn pushes_to(&self, idx: u32) -> Vec<(usize, Dir)> {
        let w = self.prep.w;
        let mut chain = Vec::new();
        let mut i = idx;
        while self.nodes[i as usize].parent != u32::MAX {
            let nd = self.nodes[i as usize];
            chain.push((nd.from as usize, Dir::ALL[nd.dir as usize]));
            i = nd.parent;
        }
        if self.prep.rev {
            // Chain runs final→root, i.e. already start→solved order. Pull of box
            // `x`→`x+d` replays forward as a push of `x+d` back by `-d`.
            chain
                .into_iter()
                .map(|(x, d)| (step(w, x, d), opposite(d)))
                .collect()
        } else {
            chain.reverse();
            chain
        }
    }
}

/// Expands forward pushes into full moves (shortest walk to each push, then the push).
pub fn expand_pushes(level: &Level, pushes: &[(usize, Dir)]) -> Vec<Dir> {
    let w = level.w;
    let mut occ = vec![false; level.w * level.h];
    for &b in &level.boxes {
        occ[b] = true;
    }
    let mut player = level.player;
    let mut out = Vec::new();
    for &(b, d) in pushes {
        let stand = step(w, b, opposite(d));
        out.extend(walk(level, &occ, player, stand));
        out.push(d);
        occ[b] = false;
        occ[step(w, b, d)] = true;
        player = b;
    }
    out
}

/// Shortest walk avoiding boxes.
pub fn walk(level: &Level, occ: &[bool], from: usize, to: usize) -> Vec<Dir> {
    if from == to {
        return Vec::new();
    }
    let w = level.w;
    let mut prev = vec![u8::MAX; occ.len()];
    let mut q = std::collections::VecDeque::from([from]);
    prev[from] = 4;
    while let Some(c) = q.pop_front() {
        if c == to {
            break;
        }
        for d in Dir::ALL {
            let nx = step(w, c, d);
            if prev[nx] == u8::MAX && !level.wall[nx] && !occ[nx] {
                prev[nx] = d as u8;
                q.push_back(nx);
            }
        }
    }
    if prev[to] == u8::MAX {
        return Vec::new();
    }
    let mut path = Vec::new();
    let mut c = to;
    while c != from {
        let d = Dir::ALL[prev[c] as usize];
        path.push(d);
        c = step(w, c, opposite(d));
    }
    path.reverse();
    path
}

pub enum Status {
    Running,
    /// Full move list (walks + pushes) from the start position.
    Solved(Vec<Dir>),
    /// Out of budget: moves toward the most promising forward state found.
    Failed(Vec<Dir>),
}

/// Forward and reverse searches interleaved; first to finish wins.
pub struct Solver {
    level: Level,
    fwd: Search,
    rev: Search,
}

impl Solver {
    /// `max_nodes` caps stored states per direction. `weight` inflates the heuristic
    /// (1 = plain A*; larger = greedier: faster, longer solutions).
    pub fn new(level: &Level, max_nodes: usize, weight: u32) -> Solver {
        Solver {
            level: level.clone(),
            fwd: Search::new(level, false, max_nodes, weight),
            rev: Search::new(level, true, max_nodes, weight),
        }
    }

    /// One direction only (diagnostics).
    pub fn one_way(level: &Level, rev: bool, max_nodes: usize, weight: u32) -> Solver {
        let mut s = Solver::new(level, max_nodes, weight);
        if rev {
            s.fwd.done = Some(Outcome::Exhausted);
        } else {
            s.rev.done = Some(Outcome::Exhausted);
        }
        s
    }

    pub fn nodes(&self) -> usize {
        self.fwd.nodes.len() + self.rev.nodes.len()
    }

    /// A state both directions reached: (forward node, reverse node).
    fn meet(&mut self) -> Option<(u32, u32)> {
        let mut hit = None;
        for &(h, i) in &self.fwd.fresh {
            if let Some(&j) = self.rev.seen.get(&h)
                && j != u32::MAX
            {
                hit = Some((i, j));
                break;
            }
        }
        if hit.is_none() {
            for &(h, j) in &self.rev.fresh {
                if let Some(&i) = self.fwd.seen.get(&h)
                    && i != u32::MAX
                {
                    hit = Some((i, j));
                    break;
                }
            }
        }
        self.fwd.fresh.clear();
        self.rev.fresh.clear();
        hit
    }

    /// Runs up to `expansions` expansions per direction.
    pub fn run(&mut self, expansions: usize) -> Status {
        self.fwd.run(expansions);
        self.rev.run(expansions);
        for s in [&self.fwd, &self.rev] {
            if let Some(Outcome::Found(i)) = s.done {
                return Status::Solved(expand_pushes(&self.level, &s.pushes_to(i)));
            }
        }
        if let Some((i, j)) = self.meet() {
            let mut p = self.fwd.pushes_to(i);
            p.extend(self.rev.pushes_to(j));
            self.fwd.done = Some(Outcome::Found(i));
            return Status::Solved(expand_pushes(&self.level, &p));
        }
        if self.fwd.done.is_some() && self.rev.done.is_some() {
            let best = if self.fwd.nodes.is_empty() {
                Vec::new()
            } else {
                self.fwd.pushes_to(self.fwd.best)
            };
            return Status::Failed(expand_pushes(&self.level, &best));
        }
        Status::Running
    }
}

/// Runs to completion. Returns the status and the number of stored states.
pub fn solve(level: &Level, max_nodes: usize, weight: u32) -> (Status, usize) {
    let mut s = match std::env::var("SOKO_DIR").as_deref() {
        Ok("f") => Solver::one_way(level, false, max_nodes, weight),
        Ok("r") => Solver::one_way(level, true, max_nodes, weight),
        _ => Solver::new(level, max_nodes, weight),
    };
    loop {
        match s.run(5_000) {
            Status::Running => continue,
            st => return (st, s.nodes()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Game, classic_levels};

    /// Classic levels the bot gives up on at the in-game budget (each still a
    /// published, solvable level — the bot's failure, not the level's).
    const KNOWN_STUMPED: &[usize] = &[153];

    /// Every classic level is solved within the in-game budget (except the known
    /// stumpers), and every solution replays legally through the real rules.
    /// Release only: ~10s optimized, minutes in debug.
    #[test]
    #[ignore = "slow in debug; run with cargo test --release -- --ignored"]
    fn classic_levels_solve() {
        for (i, t) in classic_levels().iter().enumerate() {
            let level = Level::parse(t);
            let (st, _) = solve(&level, crate::MAX_NODES, crate::WEIGHT);
            let (solved, moves) = match st {
                Status::Solved(m) => (true, m),
                Status::Failed(m) => (false, m),
                Status::Running => unreachable!(),
            };
            let mut g = Game::new(level);
            for m in moves {
                g.apply(m).expect("legal move");
            }
            assert_eq!(solved, g.is_solved(), "level {}", i + 1);
            assert_eq!(solved, !KNOWN_STUMPED.contains(&(i + 1)), "level {}", i + 1);
        }
    }

    /// A generated level is solved, and its moves replay legally.
    #[test]
    fn small_generated_level_solves() {
        for seed in 0..5 {
            let g = crate::levelgen::generate(seed, crate::levelgen::params_for(0));
            let (st, _) = solve(&g.level, crate::MAX_NODES, crate::WEIGHT);
            let Status::Solved(m) = st else {
                panic!("seed {seed}")
            };
            let mut game = Game::new(g.level);
            for d in m {
                game.apply(d).unwrap();
            }
            assert!(game.is_solved());
        }
    }
}
