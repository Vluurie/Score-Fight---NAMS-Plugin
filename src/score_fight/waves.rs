//! HAP wave inspection, custom Ruby wave preloading and spawning, and enemy stat syncing.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::Arc;

use nams_sdk::entities::eObj;
use nams_sdk::hap::system::HapSystem;
use nams_sdk::threads::Scene;
use nams_sdk::tracing::warn;
use nams_sdk::types::Hw::cVec3;
use nams_sdk::types::cModel::Behavior::EmBase::EmBase;
use nams_sdk::types::cModel::Behavior::cObj;
use nams_sdk::types::cModel::Entity::{EntityHandle, SceneEntitySystem, SpawnData};
use nams_sdk::types::hap::hap_action_state;
use nams_sdk::{game_globals, get_player};

use crate::config::ScoreFightConfig;
use crate::get_plugin_state;

use super::arena::FRAMES_PER_SECOND;
use super::state::ScoreFightState;

const ENEMY_SET_ACTION_TYPE: u32 = 0x6b;
const CUSTOM_WAVE_LOAD_TIMEOUT_SECS: f32 = 10.0;

const ARENA_CENTER_X: f32 = -648.0;
const ARENA_FLOOR_Y: f32 = 0.5;
const ARENA_CENTER_Z: f32 = 451.0;
const ARENA_MIN_X: f32 = -668.0;
const ARENA_MAX_X: f32 = -628.0;
const ARENA_MIN_Z: f32 = 433.0;
const ARENA_MAX_Z: f32 = 469.0;
const ARENA_PLAYER_SPAWN_X: f32 = -648.3;
const ARENA_PLAYER_SPAWN_Z: f32 = 464.05;

pub(crate) struct WaveAction {
    pub(crate) done: bool,
    pub(crate) enemies: Vec<EntityHandle>,
}

pub(crate) fn wave_actions(scene: &Scene<'_>) -> Option<Vec<WaveAction>> {
    let mut actions = HapSystem::get(scene).actions().peekable();
    actions.peek()?;
    let waves = actions
        .filter(|action| action.type_id() == ENEMY_SET_ACTION_TYPE)
        .map(|action| WaveAction {
            done: action.state().key == hap_action_state::DONE,
            enemies: action
                .layouts()
                .map(|layout| layout.entity_handle)
                .collect(),
        })
        .collect();
    Some(waves)
}

pub(crate) fn arena_ring_position(slot: usize, total: usize) -> [f32; 3] {
    let radius = if total <= 3 {
        10.0
    } else if total <= 8 {
        14.0
    } else {
        17.0
    };
    let angle = -FRAC_PI_2 + TAU * (slot as f32) / (total.max(1) as f32);
    let x = (ARENA_CENTER_X + radius * angle.cos()).clamp(ARENA_MIN_X, ARENA_MAX_X);
    let z = (ARENA_CENTER_Z + radius * angle.sin()).clamp(ARENA_MIN_Z, ARENA_MAX_Z);
    [x, ARENA_FLOOR_Y, z]
}

fn ensure_object_preloaded(obj_id: eObj, set_type: i32) {
    let plugin = get_plugin_state();
    let entry = (obj_id, set_type);
    if plugin.preloaded_objects.load().contains(&entry) {
        return;
    }
    let mut added = false;
    plugin.preloaded_objects.rcu(|current| {
        let mut next = Vec::clone(current);
        if !next.contains(&entry) {
            next.push(entry);
            added = true;
        }
        next
    });
    if added {
        game_globals().g_ObjReadManager.request_start(obj_id, set_type);
    }
}

pub(crate) fn release_preloaded_objects() {
    let released = get_plugin_state()
        .preloaded_objects
        .swap(Arc::new(Vec::new()));
    if released.is_empty() {
        return;
    }
    let manager = &mut game_globals().g_ObjReadManager;
    for &(obj_id, set_type) in released.iter() {
        manager.decrement(obj_id, set_type);
    }
}

pub(crate) fn tick_custom_waves(state: &mut ScoreFightState, dt: f32) {
    if !state.custom_waves_active || state.custom_waves_plan.is_empty() {
        return;
    }
    let wave_idx = state.custom_wave_cursor % state.custom_waves_plan.len();
    let wave = state.custom_waves_plan[wave_idx].clone();

    if state.custom_wave_enemies.is_empty() && !state.custom_wave_loading {
        for spec in &wave {
            ensure_object_preloaded(spec.obj_id, spec.set_type as i32);
        }
        state.custom_wave_loading = true;
        state.custom_wave_load_wait = 0.0;
    }

    if !state.custom_wave_loading {
        return;
    }

    let all_loaded = wave
        .iter()
        .all(|spec| game_globals().g_ObjReadManager.is_loaded(spec.obj_id, spec.set_type as i32));
    if !all_loaded {
        state.custom_wave_load_wait += dt / FRAMES_PER_SECOND;
        if state.custom_wave_load_wait < CUSTOM_WAVE_LOAD_TIMEOUT_SECS {
            return;
        }
        for spec in &wave {
            if !game_globals()
                .g_ObjReadManager
                .is_loaded(spec.obj_id, spec.set_type as i32)
            {
                warn!(
                    "score_fight timed out loading custom wave enemy {:?} (set_type={})",
                    spec.obj_id, spec.set_type
                );
            }
        }
    }

    let (target_x, target_z) = get_player()
        .map(|player| {
            let p = player.get_pos();
            (p.x, p.z)
        })
        .unwrap_or((ARENA_PLAYER_SPAWN_X, ARENA_PLAYER_SPAWN_Z));

    for (idx, spec) in wave.iter().enumerate() {
        if !game_globals()
            .g_ObjReadManager
            .is_loaded(spec.obj_id, spec.set_type as i32)
        {
            continue;
        }
        let pos = spec
            .pos
            .unwrap_or_else(|| arena_ring_position(idx, wave.len()));
        let yaw = (target_x - pos[0]).atan2(target_z - pos[2]);
        let pos_vec = cVec3::new(pos[0], pos[1], pos[2]);
        let mut spawn_data = SpawnData::new()
            .with_position(pos_vec)
            .with_rot_euler(&cVec3::new(0.0, yaw, 0.0))
            .with_set_type(spec.set_type)
            .build();
        if let Some(ent) = SceneEntitySystem::spawn_entity(c"", spec.obj_id, &mut spawn_data) {
            if let Some(obj) = ent.get_behavior_mut::<cObj>() {
                obj.set_pos(pos_vec);
            }
            state.custom_wave_enemies.push(ent.handle);
        }
    }

    state.custom_wave_loading = false;
    state.custom_wave_load_wait = 0.0;
    if state.custom_wave_enemies.is_empty() {
        state.custom_wave_cursor += 1;
    }
}

pub(crate) fn sync_enemy_stats(
    scene: &Scene<'_>,
    cfg: &ScoreFightConfig,
    state: &mut ScoreFightState,
) {
    let player_level = get_player().map(|player| player.level()).unwrap_or(1);
    let target_level = cfg.target_enemy_level(player_level);
    let handles: Vec<EntityHandle> = if state.custom_waves_active {
        state.custom_wave_enemies.clone()
    } else {
        wave_actions(scene)
            .unwrap_or_default()
            .into_iter()
            .filter(|wave| !wave.done)
            .flat_map(|wave| wave.enemies)
            .collect()
    };

    for enemy in handles {
        let handle_id = enemy.handle;
        if handle_id == 0 || state.level_synced.contains(&handle_id) {
            continue;
        }
        if let Some(em) = enemy.get_behavior_mut::<EmBase>() {
            em.set_level(target_level);
            let base_max_hp = em.max_health();
            let scaled_hp = cfg.scale_enemy_max_hp(base_max_hp);
            if scaled_hp != base_max_hp {
                em.init_health(scaled_hp);
            }
            state.level_synced.insert(handle_id);
        }
    }
}
