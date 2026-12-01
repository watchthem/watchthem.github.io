//! Native-only benchmark (wall-clock timing is fine here).
#![allow(clippy::disallowed_methods)]
use sokoban::{game, solver};
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let max: usize = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(2_000_000);
    let weight: u32 = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(1);
    let only: Option<usize> = args.get(3).map(|s| s.parse().unwrap());
    let mut fails = 0;
    let t0 = std::time::Instant::now();
    for (i, t) in game::classic_levels().iter().enumerate() {
        if only.is_some_and(|o| o != i + 1) {
            continue;
        }
        let l = game::Level::parse(t);
        let t1 = std::time::Instant::now();
        let (st, nodes) = solver::solve(&l, max, weight);
        let (ok, moves) = match st {
            solver::Status::Solved(m) => (true, m),
            solver::Status::Failed(m) => (false, m),
            _ => unreachable!(),
        };
        let mut g = game::Game::new(l.clone());
        for d in &moves {
            g.apply(*d).expect("illegal move");
        }
        assert_eq!(ok, g.is_solved());
        if !ok {
            fails += 1;
        }
        println!(
            "{:3} boxes={:2} ok={} moves={:4} pushes={:3} nodes={:8} ms={}",
            i + 1,
            l.box_count(),
            ok,
            moves.len(),
            g.pushes,
            nodes,
            t1.elapsed().as_millis()
        );
    }
    println!("fails={fails} total_ms={}", t0.elapsed().as_millis());
}
