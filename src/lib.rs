//! Score Fight NAMS SDK plugin entry point and host lifecycle callbacks.

#![allow(linker_messages)]

use std::sync::atomic::AtomicBool;

use nams_sdk::arc_swap::{ArcSwap, ArcSwapOption};
use nams_sdk::entities::eObj;
use nams_sdk::events::{EnemyDamageEvent, PlayerDamageEvent};
use nams_sdk::progress::phasegroups::Subphase;
use nams_sdk::services::host_services;
use nams_sdk::threads::{PluginLoad, Scene};
use nams_sdk::{OnUpdateResult, plugin_config};

use crate::config::ScoreFightConfig;
use crate::score_fight::{
    ScoreFightState, clear_save_ban, clear_trial_freeze, process_score_fight,
    release_preloaded_objects, restore_arena_music,
};
use crate::storage::{load_high_scores, merge_high_scores, save_high_scores_async};

mod config;
mod hud;
mod input;
mod prompt_hud;
mod score_fight;
mod storage;

const SAVE_SECTION: &str = "score_fight.high_scores";
const SAVE_VERSION: u16 = 1;
const SCORE_BYTES: usize = 4;

#[derive(Default)]
pub struct ScoreFightPlugin {
    /// Lock-free snapshot of the current arena and round state.
    pub(crate) state: ArcSwap<ScoreFightState>,
    /// Active Ruby-driven combat multipliers, round duration, and custom wave list.
    pub(crate) config: ArcSwap<ScoreFightConfig>,
    /// `(eObj, set_type)` pairs currently holding a `g_ObjReadManager` preload reference.
    pub(crate) preloaded_objects: ArcSwap<Vec<(eObj, i32)>>,
    /// Last Resistance Camp subphase visited before entering the arena, used on exit.
    pub(crate) return_phase: ArcSwapOption<Subphase>,
    /// True while a start or restart prompt is visible and accepts prompt input.
    pub(crate) prompt_active: AtomicBool,
    /// Set by input handling when `Start` or `Enter` is pressed on a prompt.
    pub(crate) start_requested: AtomicBool,
    /// Set by input handling when `Back` or `Esc` is pressed on a prompt.
    pub(crate) exit_requested: AtomicBool,
    /// True while `trial_stop_flags()` are applied on the start or restart prompt.
    pub(crate) trial_frozen: AtomicBool,
    /// True while swallowing remaining edges of `PAD_START` until the button is released.
    pub(crate) suppress_pad_start: AtomicBool,
    /// True while swallowing remaining edges of `PAD_BACK` until the button is released.
    pub(crate) suppress_pad_back: AtomicBool,
    /// True while swallowing remaining edges of `KEY_ESCAPE` until the key is released.
    pub(crate) suppress_key_escape: AtomicBool,
    /// True while `STA_SAVE_BAN` is active inside the arena.
    pub(crate) save_banned: AtomicBool,
    /// True while `BGM_Transition_Ignore_On` is active and must be restored on exit.
    pub(crate) music_locked: AtomicBool,
}

plugin_config!("score_fight", ScoreFightPlugin, |options| {
    options.set_on_init(on_init);
    options.set_pre_update(on_pre_update);
    options.set_on_input(input::on_input);
    options.set_on_enemy_damage(on_enemy_damage);
    options.set_on_player_damage(on_player_damage);
    options.set_on_save_write(on_save_write);
    options.set_on_save_loaded(on_save_loaded);
    options.set_on_shutdown(on_shutdown);
});

fn on_init(_load: &mut PluginLoad) {
    let persisted = load_high_scores();
    get_plugin_state().state.rcu(|current| {
        let mut next = ScoreFightState::clone(current);
        next.high_scores = persisted;
        next
    });
    config::register_ruby_api();
}

fn on_pre_update(scene: &mut Scene) -> OnUpdateResult {
    process_score_fight(scene);
    OnUpdateResult::Normal
}

fn on_enemy_damage(event: &EnemyDamageEvent) -> i32 {
    let plugin = get_plugin_state();
    let state = plugin.state.load();
    if !(state.in_arena && state.started && !state.game_over) {
        return event.damage;
    }
    plugin.config.load().scale_enemy_damage(event.damage)
}

fn on_player_damage(event: &PlayerDamageEvent) -> i32 {
    let plugin = get_plugin_state();
    let state = plugin.state.load();
    if !(state.in_arena && state.started && !state.game_over) {
        return event.damage;
    }
    plugin.config.load().scale_player_damage(event.damage)
}

fn on_save_write(slot: i32) {
    let bytes: Vec<u8> = get_plugin_state()
        .state
        .load()
        .high_scores
        .iter()
        .flat_map(|score| score.to_le_bytes())
        .collect();
    host_services()
        .save
        .write(slot, SAVE_SECTION, SAVE_VERSION, &bytes);
}

fn on_save_loaded(slot: i32) {
    let mut loaded = [0; 3];
    let Some(bytes) = host_services().save.read(slot, SAVE_SECTION, SAVE_VERSION) else {
        return;
    };
    for (score, chunk) in loaded.iter_mut().zip(bytes.chunks_exact(SCORE_BYTES)) {
        if let Ok(raw) = <[u8; SCORE_BYTES]>::try_from(chunk) {
            *score = i32::from_le_bytes(raw);
        }
    }
    let before = get_plugin_state().state.load().high_scores;
    let merged = merge_high_scores(before, loaded);
    if merged == before {
        return;
    }
    get_plugin_state().state.rcu(|current| {
        let mut next = ScoreFightState::clone(current);
        next.high_scores = merge_high_scores(next.high_scores, loaded);
        next
    });
    save_high_scores_async(merged);
}

fn on_shutdown() {
    input::clear_prompt_input();
    config::unregister_ruby_api();
    release_preloaded_objects();
    clear_save_ban();
    clear_trial_freeze();
    restore_arena_music();
    hud::close_hud();
    prompt_hud::close();
}
