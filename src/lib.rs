#![allow(linker_messages)]

use std::sync::atomic::{AtomicBool, Ordering};

use nams_sdk::arc_swap::{ArcSwap, ArcSwapOption};
use nams_sdk::entities::eObj;
use nams_sdk::events::{EnemyDamageEvent, PlayerDamageEvent};
use nams_sdk::input::{GamePadButton, GamepadInput, KeyboardInput};
use nams_sdk::progress::phasegroups::Subphase;
use nams_sdk::services::host_services;
use nams_sdk::threads::{PluginLoad, Scene, Update};
use nams_sdk::types::Hw::KeyCode;
use nams_sdk::{OnUpdateResult, plugin_config};

use crate::config::ScoreFightConfig;
use crate::score_fight::{
    ScoreFightState, clear_save_ban, clear_trial_freeze, process_score_fight,
    release_preloaded_objects, restore_arena_music,
};
use crate::storage::{load_high_scores, merge_high_scores, save_high_scores_async};

mod config;
mod hud;
mod prompt_hud;
mod score_fight;
mod storage;

const SAVE_SECTION: &str = "score_fight.high_scores";
const SAVE_VERSION: u16 = 1;
const SCORE_BYTES: usize = 4;

#[derive(Default)]
pub struct ScoreFightPlugin {
    state: ArcSwap<ScoreFightState>,
    pub(crate) config: ArcSwap<ScoreFightConfig>,
    pub(crate) preloaded_objects: ArcSwap<Vec<(eObj, i32)>>,
    return_phase: ArcSwapOption<Subphase>,
    pub(crate) start_requested: AtomicBool,
    pub(crate) exit_requested: AtomicBool,
    pub(crate) trial_frozen: AtomicBool,
    suppress_pad_start: AtomicBool,
    suppress_pad_back: AtomicBool,
    suppress_key_escape: AtomicBool,
    pub(crate) save_banned: AtomicBool,
    pub(crate) music_locked: AtomicBool,
}

plugin_config!("score_fight", ScoreFightPlugin, |options| {
    options.set_on_init(on_init);
    options.set_pre_update(on_pre_update);
    options.set_on_input(on_input);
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

fn on_pre_update(scene: &mut Scene) -> OnUpdateResult {
    process_score_fight(scene);
    OnUpdateResult::Normal
}

fn suppress_pad_button(update: &mut Update, button: GamePadButton, flag: &AtomicBool) {
    if !flag.load(Ordering::Acquire) {
        return;
    }
    let keep = !button;
    let mut any_held = false;
    for i in 0..4 {
        if let Some(device) = update.pad_device_mut(i) {
            if device.held.contains(button) {
                any_held = true;
            }
            device.pressed &= keep;
            device.released &= keep;
            device.repeat &= keep;
        }
    }
    if !any_held {
        flag.store(false, Ordering::Release);
    }
}

fn consume_pad_button_press(update: &mut Update, button: GamePadButton, flag: &AtomicBool) -> bool {
    if flag.load(Ordering::Acquire) {
        return false;
    }
    let mut pressed = false;
    for i in 0..4 {
        if let Some(device) = update.pad_device_mut(i)
            && device.pressed.contains(button)
        {
            pressed = true;
        }
    }
    if pressed {
        let keep = !button;
        for i in 0..4 {
            if let Some(device) = update.pad_device_mut(i) {
                device.pressed &= keep;
                device.released &= keep;
                device.repeat &= keep;
            }
        }
        flag.store(true, Ordering::Release);
    }
    pressed
}

fn on_input(update: &mut Update) {
    let plugin = get_plugin_state();
    suppress_pad_button(update, GamePadButton::PAD_START, &plugin.suppress_pad_start);
    suppress_pad_button(update, GamePadButton::PAD_BACK, &plugin.suppress_pad_back);
    if plugin.suppress_key_escape.load(Ordering::Acquire) {
        let kb = update.keyboard_device_mut();
        let held = kb.is_held(KeyCode::KEY_ESCAPE);
        kb.pressed.remove(KeyCode::KEY_ESCAPE);
        kb.released.remove(KeyCode::KEY_ESCAPE);
        kb.repeat.remove(KeyCode::KEY_ESCAPE);
        if !held {
            plugin.suppress_key_escape.store(false, Ordering::Release);
        }
    }

    let state = plugin.state.load();
    let wants_prompt_input = state.in_arena && (!state.started || state.game_over);
    if !wants_prompt_input {
        return;
    }

    let enter_pressed = update.keyboard_device().was_pressed(KeyCode::KEY_ENTER);
    let pad_start = consume_pad_button_press(
        update,
        GamePadButton::PAD_START,
        &plugin.suppress_pad_start,
    );
    if pad_start || enter_pressed {
        plugin.start_requested.store(true, Ordering::Release);
        return;
    }

    let pad_back = consume_pad_button_press(
        update,
        GamePadButton::PAD_BACK,
        &plugin.suppress_pad_back,
    );
    let mut esc_pressed = false;
    if !plugin.suppress_key_escape.load(Ordering::Acquire) {
        let kb = update.keyboard_device_mut();
        if kb.was_pressed(KeyCode::KEY_ESCAPE) {
            esc_pressed = true;
            kb.pressed.remove(KeyCode::KEY_ESCAPE);
            kb.released.remove(KeyCode::KEY_ESCAPE);
            kb.repeat.remove(KeyCode::KEY_ESCAPE);
            plugin.suppress_key_escape.store(true, Ordering::Release);
        }
    }
    if pad_back || esc_pressed {
        plugin.exit_requested.store(true, Ordering::Release);
    }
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
    config::unregister_ruby_api();
    release_preloaded_objects();
    clear_save_ban();
    clear_trial_freeze();
    restore_arena_music();
    hud::close_hud();
    prompt_hud::close();
}
