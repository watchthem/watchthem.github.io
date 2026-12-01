//! Self-playing Sokoban: the classic Microban sequence, then generated levels that keep
//! growing. Each level, the bot first plans (a budgeted search, spread over frames so
//! the window keeps animating), then walks the plan out one move at a time. Out of
//! budget, it plays its most promising partial line and gives up ("stumped").

use macroquad::prelude::*;
use render_cache::RenderCache;

pub mod game;
pub mod levelgen;
pub mod solver;
mod sound;

use game::{Dir, Game, Level, step};
use solver::{Solver, Status};

/// Seconds per plain step / per push, at 1x.
const STEP_T: f32 = 0.085;
const PUSH_T: f32 = 0.15;
/// Stored states per search direction before the bot gives up.
pub const MAX_NODES: usize = 150_000;
/// Heuristic inflation: greedier than A*, much faster, slightly longer solutions.
pub const WEIGHT: u32 = 3;
/// Wall-clock milliseconds of search per rendered frame.
const THINK_MS: f64 = 9.0;
/// Pause after a level ends before the next one loads.
const SOLVED_HOLD: f32 = 1.4;
const STUMPED_HOLD: f32 = 2.6;
const HUD_H: f32 = 48.0;

const BG: Color = Color::new(0.07, 0.07, 0.11, 1.0);
const FLOOR_A: Color = Color::new(0.15, 0.16, 0.22, 1.0);
const FLOOR_B: Color = Color::new(0.165, 0.175, 0.235, 1.0);
const WALL: Color = Color::new(0.33, 0.33, 0.45, 1.0);
const WALL_HI: Color = Color::new(0.44, 0.44, 0.58, 1.0);
const WALL_LO: Color = Color::new(0.22, 0.22, 0.31, 1.0);
const GOAL: Color = Color::new(0.98, 0.74, 0.26, 1.0);
const CRATE: Color = Color::new(0.78, 0.54, 0.28, 1.0);
const CRATE_EDGE: Color = Color::new(0.47, 0.30, 0.14, 1.0);
const CRATE_DONE: Color = Color::new(0.36, 0.78, 0.50, 1.0);
const CRATE_DONE_EDGE: Color = Color::new(0.16, 0.45, 0.27, 1.0);
const PLAYER: Color = Color::new(0.38, 0.72, 1.0, 1.0);
const HUD_TEXT: Color = Color::new(0.68, 0.68, 0.84, 1.0);

pub fn conf() -> Conf {
    Conf {
        window_title: "Sokoban".to_owned(),
        window_width: 900,
        window_height: 720,
        high_dpi: true,
        ..Default::default()
    }
}

// ── Levels ──────────────────────────────────────────────────────────────────────

/// Index 0.. covers the classic sequence first, then generated levels forever.
pub fn load_level(index: u32, seed: u64) -> Level {
    let classic = game::classic_levels();
    if (index as usize) < classic.len() {
        Level::parse(classic[index as usize])
    } else {
        let k = index - classic.len() as u32;
        let s = seed ^ (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        levelgen::generate(s, levelgen::params_for(k)).level
    }
}

pub fn is_classic(index: u32) -> bool {
    (index as usize) < game::classic_count()
}

// ── CLI ─────────────────────────────────────────────────────────────────────────

pub struct CliArgs {
    pub debug: bool,
    pub once: bool,
    /// `--level N` (1-based): start there instead of level 1.
    pub level: u32,
    #[cfg(not(target_arch = "wasm32"))]
    pub no_ui: bool,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn parse_cli_args() -> CliArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (base, rest) = game_common::parse_base_args(&args);
    let mut level = 1;
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--level" => {
                level = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|&n| n >= 1)
                    .unwrap_or_else(|| {
                        eprintln!("--level needs a number >= 1");
                        std::process::exit(2);
                    })
            }
            other => {
                eprintln!(
                    "unknown argument '{other}' (expected --debug, --once, --no-ui, --level N)"
                );
                std::process::exit(2);
            }
        }
    }
    CliArgs {
        debug: base.debug,
        once: base.once,
        level,
        no_ui: base.no_ui,
    }
}

#[cfg(target_arch = "wasm32")]
pub fn parse_cli_args() -> CliArgs {
    bundled_cli()
}

fn bundled_cli() -> CliArgs {
    CliArgs {
        debug: false,
        once: false,
        level: 1,
        #[cfg(not(target_arch = "wasm32"))]
        no_ui: false,
    }
}

// ── Headless ────────────────────────────────────────────────────────────────────

/// Solves level after level with no window. One `result=` line per level; `--once`
/// stops after the first.
#[cfg(not(target_arch = "wasm32"))]
pub fn run_headless(cli: CliArgs) -> ! {
    let seed = screenshot::seed();
    let mut index = cli.level - 1;
    loop {
        let level = load_level(index, seed);
        #[allow(clippy::disallowed_methods)]
        let t0 = std::time::Instant::now();
        let mut s = Solver::new(&level, MAX_NODES, WEIGHT);
        let (solved, moves) = loop {
            match s.run(2000) {
                Status::Running => {}
                Status::Solved(m) => break (true, m),
                Status::Failed(m) => break (false, m),
            }
        };
        let mut g = Game::new(level);
        for &m in &moves {
            if cli.debug {
                eprint!("{}", m.letter(g.clone().apply(m) == Some(true)));
            }
            g.apply(m).expect("solver produced an illegal move");
        }
        if cli.debug {
            eprintln!();
        }
        assert_eq!(solved, g.is_solved());
        println!(
            "result={} level={} classic={} boxes={} moves={} pushes={} nodes={} ms={}",
            if solved { "solved" } else { "stumped" },
            index + 1,
            is_classic(index),
            g.level.box_count(),
            g.moves,
            g.pushes,
            s.nodes(),
            t0.elapsed().as_millis()
        );
        if cli.once {
            std::process::exit(0);
        }
        index += 1;
    }
}

// ── Entry points ────────────────────────────────────────────────────────────────

pub fn start() {
    let cli = parse_cli_args();
    #[cfg(not(target_arch = "wasm32"))]
    if cli.no_ui {
        run_headless(cli);
    }
    macroquad::Window::from_config(conf(), async move {
        amain(cli).await;
    });
}

pub async fn play() {
    amain(bundled_cli()).await;
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn play_until_exit() -> control::ExitReason {
    amain(bundled_cli()).await
}

// ── Episode state ───────────────────────────────────────────────────────────────

enum Phase {
    Thinking(Box<Solver>),
    Playing { solved: bool },
    Done { solved: bool, t: f32 },
}

/// One move's tween: player (and maybe a box) sliding one cell.
struct Anim {
    from: usize,
    /// Box cell before/after, when the move was a push.
    push: Option<(usize, usize)>,
    t: f32,
    dur: f32,
}

struct Episode {
    index: u32,
    game: Game,
    phase: Phase,
    plan: Vec<Dir>,
    next: usize,
    anim: Option<Anim>,
    facing: Dir,
    think_time: f32,
}

impl Episode {
    fn new(index: u32, seed: u64) -> Episode {
        let level = load_level(index, seed);
        let solver = Box::new(Solver::new(&level, MAX_NODES, WEIGHT));
        Episode {
            index,
            game: Game::new(level),
            phase: Phase::Thinking(solver),
            plan: Vec::new(),
            next: 0,
            anim: None,
            facing: Dir::Down,
            think_time: 0.0,
        }
    }
}

/// Screen placement of the level's drawn bounds.
struct Geom {
    cell: f32,
    ox: f32,
    oy: f32,
    x0: usize,
    y0: usize,
    cols: usize,
    rows: usize,
}

impl Geom {
    fn new(level: &Level, sw: f32, sh: f32) -> Geom {
        let (x0, y0, x1, y1) = level.bounds();
        let cols = x1 - x0 + 1;
        let rows = y1 - y0 + 1;
        let avail_h = sh - HUD_H - 12.0;
        let cell = ((sw - 24.0) / cols as f32)
            .min(avail_h / rows as f32)
            .min(64.0)
            .floor()
            .max(4.0);
        let ox = ((sw - cell * cols as f32) * 0.5).floor();
        let oy = (HUD_H + (avail_h - cell * rows as f32) * 0.5).floor();
        Geom {
            cell,
            ox,
            oy,
            x0,
            y0,
            cols,
            rows,
        }
    }
    fn pos(&self, w: usize, i: usize) -> (f32, f32) {
        let x = (i % w) as f32 - self.x0 as f32;
        let y = (i / w) as f32 - self.y0 as f32;
        (self.ox + x * self.cell, self.oy + y * self.cell)
    }
    fn rect(&self) -> Rect {
        Rect::new(
            self.ox,
            self.oy,
            self.cols as f32 * self.cell,
            self.rows as f32 * self.cell,
        )
    }
}

fn draw_static(level: &Level, g: &Geom) {
    let w = level.w;
    let c = g.cell;
    for i in 0..level.w * level.h {
        let (x, y) = g.pos(w, i);
        if level.inside[i] {
            let checker = ((i % w) + (i / w)).is_multiple_of(2);
            draw_rectangle(x, y, c, c, if checker { FLOOR_A } else { FLOOR_B });
            if level.goal[i] {
                let (cx, cy) = (x + c * 0.5, y + c * 0.5);
                draw_circle_lines(cx, cy, c * 0.24, (c * 0.07).max(1.5), GOAL);
                draw_circle(cx, cy, c * 0.09, GOAL);
            }
        } else if level.wall[i] && level.touches_inside(i) {
            let e = (c * 0.12).max(1.0);
            draw_rectangle(x, y, c, c, WALL);
            draw_rectangle(x, y, c, e, WALL_HI);
            draw_rectangle(x, y + c - e, c, e, WALL_LO);
        }
    }
    for &f in &level.fixed {
        let (x, y) = g.pos(w, f);
        draw_crate(x, y, c, true);
    }
}

fn draw_crate(x: f32, y: f32, c: f32, done: bool) {
    let inset = c * 0.08;
    let s = c - inset * 2.0;
    let (fill, edge) = if done {
        (CRATE_DONE, CRATE_DONE_EDGE)
    } else {
        (CRATE, CRATE_EDGE)
    };
    let (x, y) = (x + inset, y + inset);
    let th = (c * 0.07).max(1.0);
    draw_rectangle(x, y, s, s, fill);
    draw_rectangle_lines(x, y, s, s, th * 1.4, edge);
    let p = s * 0.2;
    draw_line(x + p, y + p, x + s - p, y + s - p, th, edge);
    draw_line(x + s - p, y + p, x + p, y + s - p, th, edge);
    draw_rectangle_lines(x + p, y + p, s - 2.0 * p, s - 2.0 * p, th, edge);
}

fn draw_player(cx: f32, cy: f32, c: f32, facing: Dir, bob: f32) {
    let r = c * 0.34;
    let cy = cy - bob * c * 0.04;
    draw_circle(cx, cy + r * 0.15, r * 1.02, Color::new(0.0, 0.0, 0.0, 0.25));
    draw_circle(cx, cy, r, PLAYER);
    let (dx, dy) = facing.delta();
    let (dx, dy) = (dx as f32, dy as f32);
    // Eyes sit on the facing side; perpendicular offset separates them.
    let (px, py) = (-dy, dx);
    let fwd = r * 0.35;
    let sep = r * 0.38;
    for s in [-1.0, 1.0] {
        let ex = cx + dx * fwd + px * sep * s;
        let ey = cy + dy * fwd + py * sep * s - if dy == 0.0 { r * 0.15 } else { 0.0 };
        draw_circle(ex, ey, r * 0.24, WHITE);
        draw_circle(ex + dx * r * 0.1, ey + dy * r * 0.1, r * 0.12, BLACK);
    }
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

// ── Main loop ───────────────────────────────────────────────────────────────────

pub async fn amain(cli: CliArgs) -> control::ExitReason {
    let mut control = control::Control::new();
    let mut seed = control.seed();
    rand::srand(seed);
    render_cache::prewarm_glyphs(&["0123456789 Level/MovesPushThinkg.SolvdStumpe!—x"], &[22]);

    let sound = sound::Sound::load(PUSH_T).await;
    // Daily: one generated board for everyone, mid-difficulty (the classics never
    // change, so a daily on one of them would be the same every day).
    let start_index = if control.daily_mode() {
        game::classic_count() as u32 + 20
    } else {
        cli.level - 1
    };
    let mut ep = Episode::new(start_index, seed);
    let mut daily_done = false;
    let mut size = (screen_width(), screen_height());
    let mut geom = Geom::new(&ep.game.level, size.0, size.1);
    let mut cache = RenderCache::new(geom.rect());
    let mut push_count = 0u32;
    let mut shot = screenshot::Capture::from_env();

    loop {
        control.handle_keys();
        if let Some(r) = control.exit_requested() {
            break r;
        }
        let mut new_level = false;
        if let Some(s) = control.take_reseed() {
            seed = s;
            rand::srand(seed);
            ep = Episode::new(start_index, seed);
            daily_done = false;
            new_level = true;
        }

        let dt = control.scale(get_frame_time());
        match &mut ep.phase {
            Phase::Thinking(solver) => {
                if dt > 0.0 {
                    ep.think_time += dt;
                    let t0 = miniquad::date::now();
                    loop {
                        match solver.run(300) {
                            Status::Running => {
                                if (miniquad::date::now() - t0) * 1000.0 > THINK_MS {
                                    break;
                                }
                            }
                            Status::Solved(m) => {
                                ep.plan = m;
                                ep.phase = Phase::Playing { solved: true };
                                break;
                            }
                            Status::Failed(m) => {
                                ep.plan = m;
                                ep.phase = Phase::Playing { solved: false };
                                break;
                            }
                        }
                    }
                }
            }
            Phase::Playing { solved } => {
                let solved = *solved;
                let mut budget = dt;
                // Several moves per frame at high speed.
                while budget > 0.0 {
                    if let Some(a) = &mut ep.anim {
                        let need = a.dur - a.t;
                        if budget < need {
                            a.t += budget;
                            budget = 0.0;
                        } else {
                            budget -= need;
                            ep.anim = None;
                        }
                        continue;
                    }
                    if ep.next >= ep.plan.len() {
                        ep.phase = Phase::Done { solved, t: 0.0 };
                        if solved {
                            sound.solved();
                        } else {
                            sound.stumped();
                        }
                        break;
                    }
                    let d = ep.plan[ep.next];
                    ep.next += 1;
                    let from = ep.game.player;
                    let before_goals = ep.game.boxes_on_goals();
                    let pushed = ep.game.apply(d).expect("plan move is legal");
                    if cli.debug {
                        eprint!("{}", d.letter(pushed));
                    }
                    ep.facing = d;
                    let to = ep.game.player;
                    let push = pushed.then(|| (to, step(ep.game.level.w, to, d)));
                    if pushed {
                        push_count += 1;
                        sound.push(push_count);
                        let after = ep.game.boxes_on_goals();
                        if after > before_goals {
                            sound.goal(after);
                        }
                    }
                    ep.anim = Some(Anim {
                        from,
                        push,
                        t: 0.0,
                        dur: if pushed { PUSH_T } else { STEP_T },
                    });
                }
            }
            Phase::Done { solved, t } => {
                *t += dt;
                let hold = if *solved { SOLVED_HOLD } else { STUMPED_HOLD };
                if *t >= hold && !daily_done {
                    let solved = *solved;
                    if cli.debug {
                        eprintln!(
                            "\nlevel={} solved={solved} moves={} pushes={}",
                            ep.index + 1,
                            ep.game.moves,
                            ep.game.pushes
                        );
                    }
                    control.episode_complete("sokoban", solved as i64 * 1000 + ep.index as i64 + 1);
                    if control.daily_mode() {
                        let verdict = if solved {
                            "solve the board".to_owned()
                        } else {
                            "give up on the board".to_owned()
                        };
                        control::share_result(&control::daily_verdict_text(
                            "Sokoban",
                            control::daily_puzzle_number(),
                            &verdict,
                        ));
                        daily_done = true;
                    } else if cli.once {
                        #[cfg(not(target_arch = "wasm32"))]
                        std::process::exit(0);
                    } else {
                        ep = Episode::new(ep.index + 1, seed);
                        new_level = true;
                    }
                }
            }
        }

        // ── Draw ────────────────────────────────────────────────────────────────
        clear_background(BG);
        let cur = (screen_width(), screen_height());
        if new_level || cur != size {
            size = cur;
            geom = Geom::new(&ep.game.level, size.0, size.1);
            cache = RenderCache::new(geom.rect());
        }
        let level = &ep.game.level;
        cache.draw(|| draw_static(level, &geom));

        let w = level.w;
        let c = geom.cell;
        let anim_t = ep.anim.as_ref().map(|a| ease((a.t / a.dur).min(1.0)));
        let moving_box = ep.anim.as_ref().and_then(|a| a.push);
        for b in ep.game.boxes() {
            let (mut x, mut y) = geom.pos(w, b);
            if let (Some((bf, bt)), Some(t)) = (moving_box, anim_t)
                && bt == b
            {
                let (fx, fy) = geom.pos(w, bf);
                x = fx + (x - fx) * t;
                y = fy + (y - fy) * t;
            }
            let settled = moving_box.is_none_or(|(_, bt)| bt != b) || anim_t == Some(1.0);
            draw_crate(x, y, c, level.goal[b] && settled);
        }
        let (mut px, mut py) = geom.pos(w, ep.game.player);
        let mut bob = 0.0;
        if let (Some(a), Some(t)) = (&ep.anim, anim_t) {
            let (fx, fy) = geom.pos(w, a.from);
            px = fx + (px - fx) * t;
            py = fy + (py - fy) * t;
            bob = (t * std::f32::consts::PI).sin();
        }
        draw_player(px + c * 0.5, py + c * 0.5, c, ep.facing, bob);

        if !control.stream_mode() {
            draw_hud(&ep, &control.label());
        }

        shot.tick();
        screenshot::handle_hotkey();
        control.draw_overlay();
        next_frame().await;
    }
}

fn draw_hud(ep: &Episode, speed: &str) {
    let fs = 22.0;
    let y = 32.0;
    let classic = is_classic(ep.index);
    let title = if classic {
        format!("Level {}/{}", ep.index + 1, game::classic_count())
    } else {
        format!("Level {}", ep.index + 1)
    };
    draw_text(&title, 20.0, y, fs, HUD_TEXT);
    let status = match &ep.phase {
        Phase::Thinking(_) => {
            let dots = ((ep.think_time * 3.0) as usize % 3) + 1;
            format!("Thinking{}", ".".repeat(dots))
        }
        Phase::Playing { .. } => format!("Moves {}  Pushes {}", ep.game.moves, ep.game.pushes),
        Phase::Done { solved: true, .. } => {
            format!("Solved! {} moves", ep.game.moves)
        }
        Phase::Done { solved: false, .. } => "Stumped".to_owned(),
    };
    let tw = measure_text(&status, None, fs as u16, 1.0).width;
    draw_text(&status, (screen_width() - tw) * 0.5, y, fs, HUD_TEXT);
    let sw = measure_text(speed, None, fs as u16, 1.0).width;
    draw_text(speed, screen_width() - sw - 20.0, y, fs, HUD_TEXT);
    if classic {
        // Microban is free to use only with credit.
        let credit = "Microban levels by David W. Skinner";
        let cw = measure_text(credit, None, 16, 1.0).width;
        let dim = Color::new(HUD_TEXT.r, HUD_TEXT.g, HUD_TEXT.b, 0.55);
        draw_text(
            credit,
            (screen_width() - cw) * 0.5,
            screen_height() - 10.0,
            16.0,
            dim,
        );
    }
}
