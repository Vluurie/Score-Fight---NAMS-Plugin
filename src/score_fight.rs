//! Score Fight arena state machine, live Ruby config diffing, exit/restart flow, and audio cues.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use nams_sdk::progress::phase::PhaseRef;
use nams_sdk::progress::phasegroups::{Subphase, phase_jump};
use nams_sdk::progress::scenestate::{clear_scene_state, has_scene_state, set_scene_state};
use nams_sdk::runtime::sys::scene_time_scale;
use nams_sdk::threads::Scene;
use nams_sdk::types::Fw::MainSceneState;
use nams_sdk::types::cModel::Behavior::cObj;
use nams_sdk::types::cModel::Entity::EntityHandle;
use nams_sdk::world::loaded_rooms::get_current_room_no;
use nams_sdk::{game_globals, get_player, play_sound};

use crate::config::ScoreFightConfig;
use crate::get_plugin_state;
use crate::hud::{reload_hud_if_changed, show_hud};
use crate::input::clear_prompt_input;
use crate::prompt_hud;
use crate::storage::save_high_scores_async;

mod arena;
mod state;
mod waves;

pub(crate) use arena::{
    FRAMES_PER_SECOND, MusicStage, QUEST_ACTIVE_STATE, QUEST_REQ_STATE, QUEST_RUN_STATE,
    RESISTANCE_CAMP_ROOM, ROUND_DURATION_SECS, SCORE_FIGHT_PHASE_GROUP, SCORE_FIGHT_SUBPHASE,
    TITLE_PHASE_GROUP, TITLE_SUBPHASE, apply_music_stage, clear_active_quest_state,
    clear_save_ban, clear_trial_freeze, desired_combat_music_stage, is_combat_paused,
    is_external_pause_active, is_score_fight_phase, restore_arena_music, set_save_ban,
    set_trial_freeze, sync_arena_floor_collision,
};
pub(crate) use state::{RANK_MULTIPLIERS, ScoreFightState, TOP_RANK};
pub(crate) use waves::release_preloaded_objects;

use waves::{sync_enemy_stats, tick_custom_waves, wave_actions};

const ENTER_SETTLE_SECS: f32 = 0.2;
const SOUND_SHOW: &str = "core_back_menu_in";
const SOUND_HIDE: &str = "core_back_menu_out";
const SOUND_RANK_UP: &str = "core_autochip_on";
const SOUND_RANK_DOWN: &str = "core_autochip_off";
const SOUND_GAME_OVER: &str = "core_menu_error";
const SOUND_TIME_UP: &str = "core_warning";
const SOUND_NEW_RECORD: &str = "core_level_up";
const SOUND_RESTART: &str = "core_hak_noise_restart";

fn exit_arena(state: &mut ScoreFightState) {
    release_preloaded_objects();
    clear_trial_freeze();
    clear_save_ban();
    restore_arena_music();
    prompt_hud::hide();
    clear_active_quest_state();
    if has_scene_state(QUEST_RUN_STATE) {
        clear_scene_state(QUEST_RUN_STATE);
        set_scene_state(QUEST_REQ_STATE);
    }
    clear_prompt_input();
    state.reset();
    state.in_arena = false;
    let target = get_plugin_state()
        .return_phase
        .swap(None)
        .map(|saved| (*saved).clone())
        .unwrap_or_else(|| Subphase {
            pg: TITLE_PHASE_GROUP,
            name: TITLE_SUBPHASE.to_owned(),
        });
    phase_jump(&target);
}

fn apply_live_config_changes(
    scene: &Scene<'_>,
    state: &mut ScoreFightState,
    cfg: &ScoreFightConfig,
) {
    if *cfg == state.applied_config {
        return;
    }
    let waves_changed = state.applied_config.use_custom_waves != cfg.use_custom_waves
        || state.applied_config.custom_waves != cfg.custom_waves;
    let stats_changed = state.applied_config.enemy_level != cfg.enemy_level
        || (state.applied_config.enemy_hp_scale - cfg.enemy_hp_scale).abs() > f32::EPSILON;
    let duration_changed =
        (state.applied_config.round_duration_secs - cfg.round_duration_secs).abs() > f32::EPSILON;

    if duration_changed {
        let new_duration = cfg.round_duration_secs;
        state.timer = (state.timer + (new_duration - state.round_duration)).clamp(0.0, new_duration);
        state.round_duration = new_duration;
    }

    if waves_changed {
        let active_handles: Vec<EntityHandle> = if state.custom_waves_active {
            state.custom_wave_enemies.clone()
        } else {
            wave_actions(scene)
                .unwrap_or_default()
                .into_iter()
                .filter(|wave| !wave.done)
                .flat_map(|wave| wave.enemies)
                .collect()
        };
        for handle in &active_handles {
            if handle.handle != 0
                && let Some(obj) = handle.get_behavior_mut::<cObj>()
            {
                obj.terminate();
            }
        }
        state.custom_wave_enemies.clear();
        state.hp_cache.clear();
        state.level_synced.clear();
        state.custom_wave_cursor = 0;
        state.custom_wave_loading = false;
        state.custom_wave_load_wait = 0.0;
        release_preloaded_objects();
        if cfg.use_custom_waves {
            clear_active_quest_state();
            state.custom_waves_active = true;
            state.custom_waves_plan = cfg.ordered_custom_waves();
        } else {
            state.custom_waves_active = false;
            state.custom_waves_plan.clear();
            set_scene_state(QUEST_ACTIVE_STATE);
        }
    } else if stats_changed {
        state.level_synced.clear();
        state.hp_cache.clear();
    }

    state.applied_config = cfg.clone();
}

fn update_outside_arena_state(scene: &Scene<'_>) {
    let phase = PhaseRef::current(scene);
    let group = phase.group();
    let subphase = phase.subphase_name();
    if is_score_fight_phase(group, subphase) {
        return;
    }
    let plugin = get_plugin_state();
    if group == TITLE_PHASE_GROUP as i32 {
        plugin.return_phase.store(None);
        return;
    }
    if game_globals().SCENE_MANAGER.scene_state != MainSceneState::STATE_PLAY {
        return;
    }
    if get_current_room_no() == RESISTANCE_CAMP_ROOM {
        let current_matches = plugin
            .return_phase
            .load()
            .as_deref()
            .is_some_and(|saved| saved.pg == group as u32 && saved.name == subphase);
        if !current_matches {
            plugin.return_phase.store(Some(Arc::new(Subphase {
                pg: group as u32,
                name: subphase.to_owned(),
            })));
        }
    }
    clear_active_quest_state();
    if has_scene_state(QUEST_RUN_STATE) {
        clear_scene_state(QUEST_RUN_STATE);
        set_scene_state(QUEST_REQ_STATE);
    }
}

pub(crate) fn process_score_fight(scene: &Scene<'_>) {
    let plugin = get_plugin_state();
    let before = plugin.state.load_full();
    let phase = PhaseRef::current(scene);
    let in_phase = is_score_fight_phase(phase.group(), phase.subphase_name());
    if !in_phase {
        update_outside_arena_state(scene);
        if before.is_idle() {
            return;
        }
    }
    let mut state = ScoreFightState::clone(&before);
    let scores_changed = run_score_fight_tick(scene, in_phase, &mut state);
    play_sounds(&before, &state);
    if scores_changed {
        save_high_scores_async(state.high_scores);
    }
    plugin.state.store(Arc::new(state));
}

fn play_sounds(before: &ScoreFightState, after: &ScoreFightState) {
    if before.in_arena && !after.in_arena {
        play_sound(SOUND_HIDE);
    }
    let fighting = after.started && !after.game_over && !before.game_over;
    if fighting && after.rank > before.rank {
        play_sound(SOUND_RANK_UP);
    }
    if fighting && after.rank < before.rank {
        play_sound(SOUND_RANK_DOWN);
    }
    if after.game_over && !before.game_over {
        play_sound(if after.player_dead {
            SOUND_GAME_OVER
        } else {
            SOUND_TIME_UP
        });
        if after.new_record {
            play_sound(SOUND_NEW_RECORD);
        }
    }
    if before.game_over && !after.game_over && after.in_arena {
        play_sound(SOUND_RESTART);
    }
}

fn run_score_fight_tick(scene: &Scene<'_>, in_phase: bool, state: &mut ScoreFightState) -> bool {
    let plugin = get_plugin_state();

    if !in_phase {
        state.in_arena = false;
        clear_prompt_input();
        release_preloaded_objects();
        clear_trial_freeze();
        clear_save_ban();
        restore_arena_music();
        state.music_stage = MusicStage::None;
        prompt_hud::hide();
        clear_active_quest_state();
        if state.started || state.game_over || state.enter_delay > 0.0 || state.custom_waves_active
        {
            state.reset();
        }
        return false;
    }

    if game_globals().SCENE_MANAGER.scene_state == MainSceneState::STATE_LOADINGSCREEN {
        state.in_arena = false;
        clear_prompt_input();
        release_preloaded_objects();
        clear_trial_freeze();
        clear_save_ban();
        prompt_hud::hide();
        clear_active_quest_state();
        if state.started
            || state.game_over
            || state.enter_delay > 0.0
            || state.music_stage != MusicStage::None
            || state.custom_waves_active
        {
            state.reset();
        }
        return false;
    }

    state.in_arena = true;
    if show_hud() {
        play_sound(SOUND_SHOW);
    } else {
        reload_hud_if_changed();
    }

    set_save_ban();
    sync_arena_floor_collision(&mut state.arena_terrain_handles);

    if state.game_over {
        clear_active_quest_state();
        apply_music_stage(state, MusicStage::Ended);
        if plugin.exit_requested.swap(false, Ordering::AcqRel) {
            exit_arena(state);
            return false;
        }
        if plugin.start_requested.swap(false, Ordering::AcqRel) {
            clear_prompt_input();
            release_preloaded_objects();
            clear_trial_freeze();
            prompt_hud::hide();
            state.reset();
            phase_jump(&Subphase {
                pg: SCORE_FIGHT_PHASE_GROUP as u32,
                name: SCORE_FIGHT_SUBPHASE.to_owned(),
            });
        } else if !is_external_pause_active() {
            set_trial_freeze();
            prompt_hud::show_restart();
            plugin.prompt_active.store(true, Ordering::Release);
        } else {
            plugin.prompt_active.store(false, Ordering::Release);
        }
        return false;
    }

    let cfg = plugin.config.load();
    if !state.started {
        clear_active_quest_state();
        apply_music_stage(state, MusicStage::Ready);
        state.round_duration = cfg.round_duration_secs;
        state.timer = cfg.round_duration_secs;
        if plugin.exit_requested.swap(false, Ordering::AcqRel) {
            exit_arena(state);
            return false;
        }
        if plugin.start_requested.swap(false, Ordering::AcqRel) {
            plugin.prompt_active.store(false, Ordering::Release);
            clear_trial_freeze();
            prompt_hud::hide();
            state.round_duration = cfg.round_duration_secs;
            state.timer = cfg.round_duration_secs;
            state.applied_config = ScoreFightConfig::clone(&cfg);
            state.started = true;
            if cfg.use_custom_waves {
                state.custom_waves_active = true;
                state.custom_waves_plan = cfg.ordered_custom_waves();
                state.custom_wave_cursor = 0;
                state.custom_wave_loading = false;
                state.custom_wave_load_wait = 0.0;
                state.custom_wave_enemies.clear();
            } else {
                state.custom_waves_active = false;
                set_scene_state(QUEST_ACTIVE_STATE);
            }
            apply_music_stage(state, MusicStage::Opening);
            if let Some(player) = get_player() {
                state.prev_player_hp = player.get_health_player();
            }
        } else if !is_external_pause_active() {
            if state.enter_delay < ENTER_SETTLE_SECS {
                state.enter_delay += scene_time_scale() / FRAMES_PER_SECOND;
            }
            if state.enter_delay >= ENTER_SETTLE_SECS && get_player().is_some() {
                set_trial_freeze();
                prompt_hud::show_start();
                plugin.prompt_active.store(true, Ordering::Release);
            } else {
                plugin.prompt_active.store(false, Ordering::Release);
            }
        } else {
            plugin.prompt_active.store(false, Ordering::Release);
        }
        return false;
    }

    plugin.prompt_active.store(false, Ordering::Release);
    clear_trial_freeze();
    plugin.start_requested.swap(false, Ordering::AcqRel);
    plugin.exit_requested.swap(false, Ordering::AcqRel);
    if is_combat_paused() {
        return false;
    }
    let dt = scene_time_scale();
    apply_live_config_changes(scene, state, &cfg);
    if state.custom_waves_active {
        tick_custom_waves(state, dt);
    }
    sync_enemy_stats(scene, &cfg, state);
    let scores_changed = state.tick(scene, dt);

    if state.game_over {
        clear_active_quest_state();
        set_trial_freeze();
        apply_music_stage(state, MusicStage::Ended);
        prompt_hud::show_restart();
        plugin
            .prompt_active
            .store(!is_external_pause_active(), Ordering::Release);
    } else {
        let next_music = desired_combat_music_stage(
            state.music_stage,
            state.timer,
            state.round_duration,
            state.rank,
        );
        apply_music_stage(state, next_music);
        prompt_hud::hide();
    }
    scores_changed
}
