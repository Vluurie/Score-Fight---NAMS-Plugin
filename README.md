# Score Fight

Standalone NAMS SDK plugin and content mod implementing the Factory arena score challenge mode.

## Ways to Enter & Exit

1. **Quest NPC (Resistance Camp):** Talk to the **Arena Coordinator** next to the Multi-Wardrobe NPC. Leaving the arena automatically resets the quest so it can always be replayed.
2. **Chapter Select:** Open **Chapter Select -> Chapter 18 (Custom) -> Score Fight** (`2B` or `9S`).

Press **`Back` / `Esc`** on the Start or Restart prompt to exit. If entered via the Resistance Camp NPC, it returns you to the Resistance Camp; if entered via Chapter Select, it returns you to the Title Screen. Saving is disabled inside `pe10 / score_fight` so playthrough saves cannot be overwritten.

## Features

- Wave-based damage scoring with D through SSS style ranks and multipliers (`1.0x` to `3.0x`).
- Enemy level scaling synced to the player's current level.
- Persistent top-3 high scores saved immediately to the mod config directory (`high_scores.txt`) and mirrored into per-slot save data via `host_services().save`.
- Human-readable UI layouts loaded from disk at runtime (`ui/score_fight.uid.xml` and `ui/score_fight_prompt.uid.xml`) so anyone can inspect or tweak them without recompiling.
- All HUD strings and quest title entries declared in `entities/localized_strings.toml` for all 9 languages.
- Keyboard `Enter` and controller `Start` support to begin and restart rounds (even without a controller connected).
- Repeatable standalone quest (`score_fight__arena`) and custom phase (`pe10 / score_fight`) shipped as baked `.dat` archives with zero `hap_overlay` patches.
- Live hot-reloadable Ruby configuration (`ScoreFight.*`) for attack/defense/HP/level multipliers, round duration, and custom enemy waves.

## Ruby Configuration

Edit `scripts/score_fight_config.rb` (or drop your own `.rb` script in `nams/scripts/`) and save to hot-reload settings without recompiling:

```ruby
ScoreFight.reset_config
ScoreFight.set_player_attack(1.0)    # player damage dealt multiplier
ScoreFight.set_player_defense(1.0)   # > 1.0 = player takes less damage
ScoreFight.set_enemy_attack(1.0)     # enemy damage dealt multiplier
ScoreFight.set_enemy_defense(1.0)    # > 1.0 = enemies take less damage
ScoreFight.set_enemy_hp(1.0)         # enemy max HP multiplier
ScoreFight.set_enemy_level(0)        # 0 = match player level, 1..99 = fixed level
ScoreFight.set_round_duration(300.0) # seconds (5.0..3600.0)

# Optional custom waves (omit to keep the default 18 Factory waves)
ScoreFight.clear_waves
ScoreFight.add_enemy(1, "em0000", 4)
ScoreFight.add_enemy_variant(1, "em0010", 2, 1)
ScoreFight.add_enemy_at(2, "em0040", -648.0, 0.5, 445.0, 0)
```

Custom wave behavior:

- Waves run in ascending order (`1`, `2`, ...) and loop back to the first wave after the last wave is cleared. Each next wave spawns as soon as every enemy in the current wave is defeated, and enemy assets preload automatically before spawning.
- `add_enemy` and `add_enemy_variant` place enemies in an even ring around the Factory arena center `(-648.0, 0.5, 451.0)` (radius `10` for 1 to 3 enemies, `14` for 4 to 8, `17` for 9+), clamped to `x = -668..-628` and `z = 433..469`. The player spawns at `(-648.3, 0.0, 464.05)` facing `-Z`.
- `add_enemy_at` spawns 1 enemy at the exact `(x, y, z)` coordinates passed. All spawned enemies face the player.

Additional Ruby helpers:

- `ScoreFight.use_default_waves`: switch back to the built-in 18 Factory waves.
- `ScoreFight.in_arena`, `ScoreFight.score`, `ScoreFight.wave`, `ScoreFight.timer`, `ScoreFight.rank`: read-only state getters.

## Build & Install

```sh
cargo test
cargo build --release
```

Copy `mod.toml`, `entities/`, `scripts/`, `ui/`, `data/`, and the compiled `target/release/score_fight.dll` into `nams/mods/score_fight/`.

## Mod Layout

- `mod.toml`: Mod manifest.
- `scripts/score_fight_config.rb`: Default hot-reloadable Ruby configuration script.
- `entities/scripts.toml`: Registers `scripts/score_fight_config.rb` via `[[mod_script]]`.
- `ui/score_fight.uid.xml`: Main Score Fight HUD layout (editable XML translated from the binary `.uid`).
- `ui/score_fight_prompt.uid.xml`: Native start/restart prompt layout.
- `ui/score_fight.flow`: Reference UI flow definition.
- `entities/localized_strings.toml`: 9-language HUD strings and `PAUSE_QUEST_NAME_scor` quest title.
- `entities/meshes.toml`: Declarative `[[mesh_visibility]]` rules toggling Factory arena meshes during custom phase `0xe10` / `score_fight`.
- `entities/phase.toml`: Custom phase `pe10` / `score_fight` with spawn coordinates, `FactoryFirstRoom` filter rule, state binds, and Chapter Select entry under Chapter 18 (number `2`).
- `entities/char_name_scorefightnpc.toml`: Localized display name for the Arena Coordinator NPC.
- `entities/quest_score_fight__arena.toml`: Repeatable quest definition (`p100,p200,p300`) with `[run.2]` for active combat state.
- `entities/hap_groups.toml`: `[[hap_group]]` rule disabling `r120` story enemies (`0x7f9cecfa`) during `pe10 / score_fight`.
- `data/phe/pe10.dat`: Phase archive containing `pe10_sub.bxm`, `pe10_hap.pak` (arena groups, `SeamlessMapStopArea`, 18 looping waves, and `vm_anchor`), and `pe10_29fe8332_scp.bin` (minimal script keeping the mruby VM active inside `pe10 / score_fight`).
- `data/quest/score_fight__arena.dat`: Standalone quest archive containing `score_fight__arena_hap.pak` (NPC layout, phase jump, script action) and compiled NPC script `score_fight__arena_5c0f0001_scp.bin`.
- `src/lib.rs`: `plugin_config!` entry point, damage scaling callbacks, save callbacks, and `Start`/`Enter` + `Back`/`Esc` input handling.
- `src/config.rs`: `ScoreFightConfig` state, damage/HP/level scaling helpers, and `ScoreFight.*` Ruby module registration.
- `src/score_fight.rs`: Arena state machine, configurable countdown, default/custom wave spawning, style/rank progression, repeatable quest reset, and sound cues.
- `src/hud.rs`: Main HUD widget and shared disk-based `.uid.xml` loader.
- `src/prompt_hud.rs`: Native start/restart prompt widget.
- `src/storage.rs`: Mod/config path helpers, non-blocking atomic disk persistence, and top-3 high-score merging.
