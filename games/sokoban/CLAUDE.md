# Sokoban

Self-playing Sokoban. Plays the 155 Microban levels in order, then generated levels forever
(growing to a size cap). Per level: the bot searches for a full plan ("Thinking…", spread
over frames), then walks it out. Out of budget it plays its most promising partial line and
gives up ("Stumped"); either way it moves on to the next level.

## Source layout

| File | Contents |
|------|----------|
| `src/game.rs` | `Level` (XSB parse, padded grid), `Game` (`apply(Dir)`), Microban loader |
| `src/solver.rs` | `Solver`: forward + reverse best-first, meet-in-the-middle; `expand_pushes`/`walk` |
| `src/levelgen.rs` | Room carve → goals → reverse-pull scatter; certificate check |
| `src/lib.rs` | Loop, phases (`Thinking`/`Playing`/`Done`), rendering, HUD, CLI |
| `src/sound.rs` | Crate scrape, goal tick (pentatonic, rises per goal filled), solved/stumped |
| `levels/microban.txt` | Microban by David W. Skinner — freely distributable **with credit** (header) |
| `examples/bench_classic.rs`, `examples/bench_gen.rs` | Native solver benchmarks |

## Levels

- **Classic**: Microban, not the original Thinking Rabbit set (copyrighted). Parsed from the
  sneezingtiger.com text mirror; title lines dropped. Level 155 has boxes on goals sealed
  inside wall pockets — `Level::from_parts` turns any box outside the player's walkable
  region into `fixed` (drawn, but a wall to the rules; its goal removed). It asserts such a
  box is on a goal, else the level would be unsolvable.
- **Generated** (`levelgen::params_for(k)`, k = index past the classics): interior 9×7 →
  26×16, boxes 4 → 14, capped from k≈33 on. Solvable **by construction**: start from the
  solved position and apply random *pulls* (inverse of a push); the reversed pulls are a
  solution. `generate` replays that solution through `Game::apply` before returning and
  retries on any failure, so an unproven level can't escape the module. The solver is
  never used to accept a level — otherwise generated levels could never stump the bot.
- Walk shape: 55% "keep pulling the same box the same way" (boxes travel instead of
  jittering), score = Σ manhattan(box, its goal) + 4/box off-goal + 2/box switch; the walk
  is truncated at its best-scoring prefix. Walk length past ~24×boxes changes nothing
  (the truncation decides). Rooms: corridor-ish rectangles (one side 1–2) plus the odd 3×3,
  ~45% floor, pillars that keep connectivity, dead-end nubs pruned.
- Own splitmix PRNG, seeded from `control.seed()` ^ level index — never quad-rand.
- Daily mode plays generated level `classic_count + 21` (the classics never change).

## Solver (`solver.rs`)

State = sorted box cells + player *region* (normalized to its smallest cell); edges are
pushes, walking is free. `Solver` runs two `Search`es side by side with the same zobrist
tables, so `meet()` can also join them on any state both reached:

- **Forward** (pushes, start → goals): dead squares, freeze deadlocks on the pushed box.
- **Reverse** (pulls, solved position → start; one root per free region of the solved
  position, goal = all boxes on start cells *and* region contains the start cell). This
  is what cracked the packing-order levels: forward fails 93/139/144/146 at 300k states,
  reverse solves all four in milliseconds.
- Heuristic: Hungarian min-cost box→target matching over lone-box push distances
  (admissible; `None` = no matching = deadlock, pruned). Priority `g + WEIGHT·h`,
  `WEIGHT = 3` (vs 1: hard levels 10-100x faster, solutions slightly longer).
- Budget `MAX_NODES = 150_000` stored states per direction (~15MB each). Every solved
  classic needs ≤ 104k total. `Failed` replays the forward search's lowest-h state.

**Measured** (native release, `bench_classic 150000 3`): 154/155 classics, all but 153 under
0.5s, whole set ~8s. **Level 153 stumps the bot**, and nothing tried cracked it — forward
and reverse at 14M states each, weights 1–10, meet-in-the-middle, a box-at-a-time macro
search, PI-corral pruning (no measurable gain anywhere; removed). It's a long transport
level (10 boxes through three 2-wide rooms joined by single-cell gaps). Kept as a known
stumper (`KNOWN_STUMPED` in the test) rather than special-cased.

Generated, `bench_gen 150000 3`: all solved through k=20 (≤ 0.2s); at the size cap ~1 in 20
stumps (5s native). Soak `HCG_SEED=1 --level 156`, 80 levels: 0 stumps, avg 40ms.

**Fixed bug**: the open-list key packed the node index into 22 bits; past 4.19M nodes it
aliased other nodes. Now 26 bits (f 22 | h 16 | idx 26).

## Rendering / loop (`lib.rs`)

`Geom` fits `Level::bounds()` (cells touching the walkable region) under a 48px HUD, cell
≤ 64px. Static floor/walls/goals/fixed boxes in a `RenderCache` (rebuilt on new level or
resize); crates and player live. Moves tween (`STEP_T` 0.085s, `PUSH_T` 0.15s); several
moves per frame at high speed. Thinking runs `Solver::run(300)` slices until `THINK_MS`
(9ms) of wall clock per frame, skipped while paused. Crate turns green on a goal only once
its tween lands.

## Gotchas

- `gen` is a reserved keyword in edition 2024 — the module is `levelgen`.
- Inserting `sokoban` into `GAME_NAMES` renumbered spider/sudoku/tetris/water-sort: their
  pages must be rebuilt (`mise run deploy` does it) or they run the wrong game.

## Running

```bash
mise run run sokoban
target/release/sokoban --level 153            # jump to a level (1-based)
HCG_SEED=1 target/release/sokoban --no-ui --level 156   # soak: one result= line per level
cargo test --release -p sokoban -- --include-ignored    # incl. every classic level (~5s)
target/release/examples/bench_classic 150000 3 [level]  # SOKO_DIR=f|r: one direction only
target/release/examples/bench_gen 150000 3 0,20,40 20   # SHOW=1 prints a sample level
```
