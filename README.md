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

## Build & Install

```sh
cargo test
cargo build --release
```

Copy `mod.toml`, `entities/`, `ui/`, `data/`, and the compiled `target/release/score_fight.dll` into `nams/mods/score_fight/`.

## Mod Layout

- `mod.toml`: Mod manifest.
- `ui/score_fight.uid.xml`: Main Score Fight HUD layout (editable XML translated from the binary `.uid`).
- `ui/score_fight_prompt.uid.xml`: Native start/restart prompt layout.
- `ui/score_fight.flow`: Reference UI flow definition.
- `entities/localized_strings.toml`: 9-language HUD strings and `PAUSE_QUEST_NAME_scor` quest title.
- `entities/meshes.toml`: Declarative `[[mesh_visibility]]` rules toggling Factory arena meshes during custom phase `0xe10` / `score_fight`.
- `entities/phase.toml`: Custom phase `pe10` / `score_fight` with spawn coordinates, `FactoryFirstRoom` filter rule, state binds, and Chapter Select entry under Chapter 18 (number `2`).
- `entities/char_name_scorefightnpc.toml`: Localized display name for the Arena Coordinator NPC.
- `entities/quest_score_fight__arena.toml`: Repeatable quest definition (`p100,p200,p300`) with `[run.2]` for active combat state.
- `entities/hap_groups.toml`: `[[hap_group]]` rule disabling `r120` story enemies (`0x7f9cecfa`) during `pe10 / score_fight`.
- `data/phe/pe10.dat`: Standalone custom phase archive containing `pe10_sub.bxm` and `pe10_hap.pak` (arena groups, `SeamlessMapStopArea`, and 18 looping enemy waves).
- `data/quest/score_fight__arena.dat`: Standalone quest archive containing `score_fight__arena_hap.pak` (NPC layout, phase jump, script action) and compiled NPC script `score_fight__arena_5c0f0001_scp.bin`.
- `src/lib.rs`: `plugin_config!` entry point, save callbacks, and `Start`/`Enter` + `Back`/`Esc` input handling.
- `src/score_fight.rs`: Arena state machine, self-managed 5-minute countdown, wave tracking, style/rank progression, repeatable quest reset, and sound cues.
- `src/hud.rs`: Main HUD widget and shared disk-based `.uid.xml` loader.
- `src/prompt_hud.rs`: Native start/restart prompt widget.
- `src/storage.rs`: Mod/config path helpers, non-blocking atomic disk persistence, and top-3 high-score merging.
