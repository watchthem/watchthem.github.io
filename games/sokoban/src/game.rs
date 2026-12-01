//! Rules and state: a `Level` (static walls/goals + start position) and a `Game` (the
//! live player/box positions, stepped one move at a time).

pub const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Right,
    Down,
    Left,
}

impl Dir {
    pub const ALL: [Dir; 4] = [Dir::Up, Dir::Right, Dir::Down, Dir::Left];
    pub fn delta(self) -> (i32, i32) {
        DIRS[self as usize]
    }
    pub fn letter(self, push: bool) -> char {
        let c = ['u', 'r', 'd', 'l'][self as usize];
        if push { c.to_ascii_uppercase() } else { c }
    }
}

/// Static board. The grid is padded by one wall on every side, so a neighbour lookup
/// from any floor cell never leaves the array.
#[derive(Clone, Debug)]
pub struct Level {
    pub w: usize,
    pub h: usize,
    pub wall: Vec<bool>,
    pub goal: Vec<bool>,
    /// Floor reachable from the start (by walking, ignoring boxes) — everything else
    /// is drawn as empty background, not floor.
    pub inside: Vec<bool>,
    pub boxes: Vec<usize>,
    /// Boxes already on goals sealed off from the player's region (decoration in a few
    /// classic levels): drawn, but walls as far as rules and the solver are concerned.
    pub fixed: Vec<usize>,
    pub player: usize,
}

impl Level {
    /// Parses one level in the standard XSB characters (`#@+$*.` and space).
    pub fn parse(text: &str) -> Level {
        let rows: Vec<&str> = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with(';'))
            .collect();
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0) + 2;
        let h = rows.len() + 2;
        let mut wall = vec![false; w * h];
        let mut goal = vec![false; w * h];
        let mut boxes = Vec::new();
        let mut player = 0;
        for (y, row) in rows.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                let i = (y + 1) * w + x + 1;
                match ch {
                    '#' => wall[i] = true,
                    '.' => goal[i] = true,
                    '$' => boxes.push(i),
                    '*' => {
                        boxes.push(i);
                        goal[i] = true;
                    }
                    '@' => player = i,
                    '+' => {
                        player = i;
                        goal[i] = true;
                    }
                    _ => {}
                }
            }
        }
        // Padding ring is wall.
        for x in 0..w {
            wall[x] = true;
            wall[(h - 1) * w + x] = true;
        }
        for y in 0..h {
            wall[y * w] = true;
            wall[y * w + w - 1] = true;
        }
        Level::from_parts(w, h, wall, goal, boxes, player)
    }

    pub fn from_parts(
        w: usize,
        h: usize,
        mut wall: Vec<bool>,
        goal: Vec<bool>,
        mut boxes: Vec<usize>,
        player: usize,
    ) -> Level {
        let mut inside = vec![false; w * h];
        let mut stack = vec![player];
        inside[player] = true;
        while let Some(c) = stack.pop() {
            for d in Dir::ALL {
                let n = step(w, c, d);
                if !wall[n] && !inside[n] {
                    inside[n] = true;
                    stack.push(n);
                }
            }
        }
        // Unreachable non-wall cells (outside the outer wall) become wall so the solver
        // never has to special-case them.
        for i in 0..w * h {
            if !inside[i] {
                wall[i] = true;
            }
        }
        let mut goal = goal;
        let fixed: Vec<usize> = boxes.iter().copied().filter(|&b| !inside[b]).collect();
        for &f in &fixed {
            assert!(goal[f], "sealed box off-goal: unsolvable level");
            goal[f] = false;
        }
        boxes.retain(|&b| inside[b]);
        boxes.sort_unstable();
        Level {
            w,
            h,
            wall,
            goal,
            inside,
            boxes,
            fixed,
            player,
        }
    }

    /// Trimmed size in cells (without padding), used for layout.
    pub fn bounds(&self) -> (usize, usize, usize, usize) {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for i in 0..self.w * self.h {
            let solid = self.inside[i] || (self.wall[i] && self.touches_inside(i));
            if solid {
                let (x, y) = (i % self.w, i / self.w);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
        (x0, y0, x1, y1)
    }

    /// A wall cell drawn as wall: one touching (8-neighbourhood) reachable floor.
    pub fn touches_inside(&self, i: usize) -> bool {
        let (x, y) = ((i % self.w) as i32, (i / self.w) as i32);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0
                    && ny >= 0
                    && (nx as usize) < self.w
                    && (ny as usize) < self.h
                    && self.inside[ny as usize * self.w + nx as usize]
                {
                    return true;
                }
            }
        }
        false
    }

    pub fn box_count(&self) -> usize {
        self.boxes.len()
    }
}

#[inline]
pub fn step(w: usize, c: usize, d: Dir) -> usize {
    match d {
        Dir::Up => c - w,
        Dir::Right => c + 1,
        Dir::Down => c + w,
        Dir::Left => c - 1,
    }
}

/// Live play state.
#[derive(Clone, Debug)]
pub struct Game {
    pub level: Level,
    pub player: usize,
    /// `has_box[cell]`.
    pub has_box: Vec<bool>,
    pub moves: u32,
    pub pushes: u32,
}

impl Game {
    pub fn new(level: Level) -> Game {
        let mut has_box = vec![false; level.w * level.h];
        for &b in &level.boxes {
            has_box[b] = true;
        }
        Game {
            player: level.player,
            level,
            has_box,
            moves: 0,
            pushes: 0,
        }
    }

    /// Applies one move. `Some(true)` = it pushed a box, `Some(false)` = plain step,
    /// `None` = illegal (into a wall, or a push into a wall/box).
    pub fn apply(&mut self, d: Dir) -> Option<bool> {
        let w = self.level.w;
        let n = step(w, self.player, d);
        if self.level.wall[n] {
            return None;
        }
        if self.has_box[n] {
            let t = step(w, n, d);
            if self.level.wall[t] || self.has_box[t] {
                return None;
            }
            self.has_box[n] = false;
            self.has_box[t] = true;
            self.player = n;
            self.moves += 1;
            self.pushes += 1;
            return Some(true);
        }
        self.player = n;
        self.moves += 1;
        Some(false)
    }

    pub fn boxes_on_goals(&self) -> usize {
        (0..self.has_box.len())
            .filter(|&i| self.has_box[i] && self.level.goal[i])
            .count()
    }

    pub fn is_solved(&self) -> bool {
        self.boxes_on_goals() == self.level.box_count()
    }

    pub fn boxes(&self) -> Vec<usize> {
        (0..self.has_box.len())
            .filter(|&i| self.has_box[i])
            .collect()
    }
}

/// The classic sequence: David W. Skinner's Microban (freely distributable with credit).
pub const MICROBAN: &str = include_str!("../levels/microban.txt");

pub fn classic_levels() -> Vec<&'static str> {
    let body: String = MICROBAN
        .lines()
        .filter(|l| !l.starts_with(';'))
        .collect::<Vec<_>>()
        .join("\n");
    // Leak once: a `&'static str` per level keeps call sites simple.
    let body: &'static str = Box::leak(body.into_boxed_str());
    body.split("\n\n")
        .map(|s| s.trim_matches('\n'))
        .filter(|s| !s.trim().is_empty())
        .collect()
}

pub fn classic_count() -> usize {
    classic_levels().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_levels_parse() {
        let ls = classic_levels();
        assert_eq!(ls.len(), 155);
        for (i, t) in ls.iter().enumerate() {
            let l = Level::parse(t);
            let goals = l.goal.iter().filter(|&&g| g).count();
            assert_eq!(goals, l.box_count(), "level {}", i + 1);
            assert!(l.box_count() > 0);
            for &b in &l.boxes {
                assert!(l.inside[b], "level {} box outside", i + 1);
            }
        }
    }
}
