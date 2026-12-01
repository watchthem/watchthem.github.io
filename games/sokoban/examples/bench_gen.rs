//! Native-only benchmark (wall-clock timing is fine here).
#![allow(clippy::disallowed_methods)]
use sokoban::{game, levelgen, solver};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let max: usize = a[1].parse().unwrap();
    let weight: u32 = a[2].parse().unwrap();
    let ks: Vec<u32> = a[3].split(',').map(|s| s.parse().unwrap()).collect();
    let seeds: u64 = a.get(4).map(|s| s.parse().unwrap()).unwrap_or(10);
    let show = std::env::var("SHOW").is_ok();
    for k in ks {
        let (mut ok, mut tot_ms, mut max_ms, mut max_nodes, mut mv, mut cert) =
            (0, 0u128, 0u128, 0, 0, 0);
        for s in 0..seeds {
            let t0 = std::time::Instant::now();
            let g = levelgen::generate(s * 1_000_003 + k as u64, levelgen::params_for(k));
            let gen_ms = t0.elapsed().as_millis();
            if show && s == 0 {
                print_level(&g.level);
            }
            let t1 = std::time::Instant::now();
            let (st, nodes) = solver::solve(&g.level, max, weight);
            let ms = t1.elapsed().as_millis();
            tot_ms += ms;
            max_ms = max_ms.max(ms);
            max_nodes = max_nodes.max(nodes);
            cert += g.solution.len();
            if let solver::Status::Solved(m) = st {
                let mut gm = game::Game::new(g.level.clone());
                for d in &m {
                    gm.apply(*d).unwrap();
                }
                assert!(gm.is_solved());
                ok += 1;
                mv += m.len();
            }
            if gen_ms > 50 {
                eprintln!("slow gen {gen_ms}ms k={k}");
            }
        }
        println!(
            "k={k:3} {:?} solved={ok}/{seeds} avg_ms={} max_ms={max_ms} max_nodes={max_nodes} avg_moves={} cert_moves={}",
            levelgen::params_for(k),
            tot_ms / seeds as u128,
            mv.checked_div(ok).unwrap_or(0),
            cert / seeds as usize
        );
    }
}
fn print_level(l: &game::Level) {
    let bx: std::collections::HashSet<usize> = l.boxes.iter().copied().collect();
    for y in 0..l.h {
        let mut s = String::new();
        for x in 0..l.w {
            let i = y * l.w + x;
            s.push(if l.wall[i] {
                if l.touches_inside(i) { '#' } else { ' ' }
            } else if i == l.player {
                '@'
            } else if bx.contains(&i) {
                if l.goal[i] { '*' } else { '$' }
            } else if l.goal[i] {
                '.'
            } else {
                ' '
            });
        }
        println!("{s}");
    }
}
