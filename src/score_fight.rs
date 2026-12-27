use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, TAU};
use std::ffi::CStr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use nams_sdk::audio::sound::play_background_music;
use nams_sdk::entities::{TerrainChunk, eObj, get_all_behaviors_mut};
use nams_sdk::hap::system::HapSystem;
use nams_sdk::progress::phase::PhaseRef;
use nams_sdk::progress::phasegroups::{Subphase, phase_jump};
use nams_sdk::progress::scenestate::{clear_scene_state, has_scene_state, set_scene_state};
use nams_sdk::runtime::sys::scene_time_scale;
use nams_sdk::threads::Scene;
use nams_sdk::tracing::warn;
use nams_sdk::types::Fw::MainSceneState;
use nams_sdk::types::Hw::cVec3;
use nams_sdk::types::cModel::Behavior::BAB::BehaviorAppBase;
use nams_sdk::types::cModel::Behavior::EmBase::EmBase;
use nams_sdk::types::cModel::Behavior::cObj;
use nams_sdk::types::cModel::Entity::{EntityHandle, SceneEntitySystem, SpawnData};
use nams_sdk::types::hap::hap_action_state;
use nams_sdk::types::lib::Game::{STA_FLAGS_BITS_0, STA_FLAGS_BITS_1, STOP_FLAGS_BITS_0};
use nams_sdk::world::loaded_rooms::get_current_room_no;
use nams_sdk::{game_globals, get_player, play_sound};

use crate::config::{CustomEnemySpec, ScoreFightConfig};
use crate::get_plugin_state;
use crate::hud::show_hud;
use crate::prompt_hud;
use crate::storage::save_high_scores_async;

pub(crate) const SCORE_FIGHT_PHASE_GROUP: i32 = 0xe10;
pub(crate) const SCORE_FIGHT_SUBPHASE: &str = "score_fight";
const QUEST_REQ_STATE: &str = "score_fight__arena/REQ";
const QUEST_RUN_STATE: &str = "score_fight__arena/RUN_1";
const QUEST_ACTIVE_STATE: &str = "score_fight__arena/RUN_2";
const TITLE_PHASE_GROUP: u32 = 0xF00;
const TITLE_SUBPHASE: &str = "START";
const RESISTANCE_CAMP_ROOM: u32 = 0x110;
const ENEMY_SET_ACTION_TYPE: u32 = 0x6b;
const FRAMES_PER_SECOND: f32 = 60.0;
const ENTER_SETTLE_SECS: f32 = 0.2;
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
pub(crate) const ROUND_DURATION_SECS: f32 = 300.0;
pub(crate) const TOP_RANK: usize = 6;
pub(crate) const RANK_MULTIPLIERS: [f32; 7] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
const STYLE_DAMAGE_PER_RANK: [f32; 7] = [400.0, 600.0, 800.0, 1000.0, 1300.0, 1600.0, 2000.0];
const STYLE_DRAIN_PER_SECOND: [f32; 7] = [0.0, 0.06, 0.08, 0.1, 0.13, 0.16, 0.2];
const STYLE_AFTER_RANK_UP: f32 = 0.15;
const STYLE_AFTER_RANK_DOWN: f32 = 0.6;
const STYLE_AFTER_HIT: f32 = 0.3;
const SOUND_SHOW: &str = "core_back_menu_in";
const SOUND_HIDE: &str = "core_back_menu_out";
const SOUND_RANK_UP: &str = "core_autochip_on";
const SOUND_RANK_DOWN: &str = "core_autochip_off";
const SOUND_GAME_OVER: &str = "core_menu_error";
const SOUND_TIME_UP: &str = "core_warning";
const SOUND_NEW_RECORD: &str = "core_level_up";
const SOUND_RESTART: &str = "core_hak_noise_restart";

const ARENA_COLLISION_INTACT: &CStr = c"g10822break_01";
const ARENA_COLLISION_BROKEN_A: &CStr = c"g10822break_02";
const ARENA_COLLISION_BROKEN_B: &CStr = c"g10822break_03";

const BGM_TRANSITION_IGNORE_ON: &CStr = c"BGM_Transition_Ignore_On";
const BGM_TRANSITION_IGNORE_OFF: &CStr = c"BGM_Transition_Ignore_Off";
const BGM_PHASE_CHANGE: &CStr = c"BGM_Phase_Change";
const BGM_FX_ROBOT_ROOM: &CStr = c"BGM_Set_Fx_Robot_Room";
const BGM_VOCAL_OFF: &CStr = c"BGM_Vocal_Off";
const BGM_VOCAL_ON: &CStr = c"BGM_Vocal_On";
const BGM_LAYER_QUIET: &CStr = c"BGM_Set_Layer_Quiet";
const BGM_LAYER_MIDDLE: &CStr = c"BGM_Set_Layer_Middle";
const BGM_LAYER_DYNAMIC: &CStr = c"BGM_Set_Layer_Dynamic";
const BGM_BATTLE_AB: &CStr = c"BGM_Set_Bt_Battle_AB";
const BGM_BATTLE_C: &CStr = c"BGM_Set_Bt_Battle_C";
const BGM_BATTLE_E_CHORUS: &CStr = c"BGM_Set_Bt_Battle_E_Chorus";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum MusicStage {
    None,
    Ready,
    Opening,
    Dynamic,
    Climax,
    Overdrive,
    Ended,
}

#[derive(Clone)]
pub(crate) struct ScoreFightState {
    pub(crate) score: i32,
    pub(crate) rank: usize,
    pub(crate) style: f32,
    pub(crate) game_over: bool,
    pub(crate) started: bool,
    pub(crate) player_dead: bool,
    pub(crate) new_record: bool,
    pub(crate) in_arena: bool,
    pub(crate) timer: f32,
    round_duration: f32,
    enter_delay: f32,
    music_stage: MusicStage,
    pub(crate) high_scores: [i32; 3],
    hp_cache: HashMap<u32, i32>,
    level_synced: HashSet<u32>,
    arena_terrain_handles: Vec<EntityHandle>,
    custom_waves_active: bool,
    custom_waves_plan: Vec<Vec<CustomEnemySpec>>,
    custom_wave_cursor: usize,
    custom_wave_loading: bool,
    custom_wave_load_wait: f32,
    custom_wave_enemies: Vec<EntityHandle>,
    prev_player_hp: i32,
    pub(crate) waves_completed: u32,
    pub(crate) total_damage_dealt: i64,
    pub(crate) enemies_alive: u32,
    pub(crate) current_wave_index: i32,
}

impl ScoreFightState {
    pub(crate) fn new() -> Self {
        Self {
            score: 0,
            rank: 0,
            style: 0.0,
            game_over: false,
            started: false,
            player_dead: false,
            new_record: false,
            in_arena: false,
            timer: ROUND_DURATION_SECS,
            round_duration: ROUND_DURATION_SECS,
            enter_delay: 0.0,
            music_stage: MusicStage::None,
            high_scores: [0; 3],
            hp_cache: HashMap::new(),
            level_synced: HashSet::new(),
            arena_terrain_handles: Vec::new(),
            custom_waves_active: false,
            custom_waves_plan: Vec::new(),
            custom_wave_cursor: 0,
            custom_wave_loading: false,
            custom_wave_load_wait: 0.0,
            custom_wave_enemies: Vec::new(),
            prev_player_hp: 0,
            waves_completed: 0,
            total_damage_dealt: 0,
            enemies_alive: 0,
            current_wave_index: -1,
        }
    }

    fn is_idle(&self) -> bool {
        !self.in_arena
            && !self.started
            && !self.game_over
            && self.enter_delay == 0.0
            && self.music_stage == MusicStage::None
            && !self.custom_waves_active
            && self.custom_wave_enemies.is_empty()
    }

    pub(crate) fn reset(&mut self) {
        let hs = self.high_scores;
        let in_arena = self.in_arena;
        *self = Self::new();
        self.high_scores = hs;
        self.in_arena = in_arena;
    }

    pub(crate) fn multiplier(&self) -> f32 {
        RANK_MULTIPLIERS.get(self.rank).copied().unwrap_or(1.0)
    }

    fn gain_style(&mut self, damage: i32) {
        let needed = STYLE_DAMAGE_PER_RANK
            .get(self.rank)
            .copied()
            .unwrap_or(f32::MAX);
        self.style += damage as f32 / needed;
        if self.style < 1.0 {
            return;
        }
        if self.rank < TOP_RANK {
            self.rank += 1;
            self.style = STYLE_AFTER_RANK_UP;
        } else {
            self.style = 1.0;
        }
    }

    fn drain_style(&mut self, dt: f32) {
        let drain = STYLE_DRAIN_PER_SECOND
            .get(self.rank)
            .copied()
            .unwrap_or(0.0);
        self.style -= drain * dt / FRAMES_PER_SECOND;
        if self.style >= 0.0 {
            return;
        }
        if self.rank > 0 {
            self.rank -= 1;
            self.style = STYLE_AFTER_RANK_DOWN;
        } else {
            self.style = 0.0;
        }
    }

    fn on_player_hit(&mut self) {
        if self.rank > 0 {
            self.rank -= 1;
        }
        self.style = self.style.min(STYLE_AFTER_HIT);
    }

    fn update_high_scores(&mut self) -> bool {
        let before = self.high_scores;
        let s = self.score;
        if s > self.high_scores[0] {
            self.high_scores[2] = self.high_scores[1];
            self.high_scores[1] = self.high_scores[0];
            self.high_scores[0] = s;
        } else if s > self.high_scores[1] {
            self.high_scores[2] = self.high_scores[1];
            self.high_scores[1] = s;
        } else if s > self.high_scores[2] {
            self.high_scores[2] = s;
        }
        self.high_scores != before
    }

    fn finish(&mut self) -> bool {
        self.game_over = true;
        self.new_record = self.score > self.high_scores[0];
        self.update_high_scores()
    }

    fn poll_damage(&mut self, scene: &Scene<'_>) -> i32 {
        let mut frame_damage = 0i32;
        let mut seen_handles: Vec<u32> = Vec::new();
        let mut alive_count = 0u32;

        if self.custom_waves_active {
            for enemy in &self.custom_wave_enemies {
                let handle_id = enemy.handle;
                if handle_id == 0 {
                    continue;
                }
                seen_handles.push(handle_id);
                match read_enemy_hp(enemy) {
                    Some(hp) => {
                        if hp > 0 {
                            alive_count += 1;
                        }
                        if let Some(&prev_hp) = self.hp_cache.get(&handle_id)
                            && hp < prev_hp
                        {
                            frame_damage += prev_hp - hp;
                        }
                        self.hp_cache.insert(handle_id, hp);
                    }
                    None => {
                        if let Some(prev_hp) = self.hp_cache.remove(&handle_id)
                            && prev_hp > 0
                        {
                            frame_damage += prev_hp;
                        }
                    }
                }
            }

            let stale: Vec<u32> = self
                .hp_cache
                .keys()
                .filter(|k| !seen_handles.contains(k))
                .copied()
                .collect();
            for handle_id in stale {
                if let Some(prev_hp) = self.hp_cache.remove(&handle_id)
                    && prev_hp > 0
                {
                    frame_damage += prev_hp;
                }
            }

            if !self.custom_wave_loading
                && !self.custom_wave_enemies.is_empty()
                && alive_count == 0
            {
                self.custom_wave_enemies.clear();
                self.waves_completed += 1;
                self.custom_wave_cursor += 1;
            }
            self.enemies_alive = alive_count;
            let wave_count = self.custom_waves_plan.len();
            self.current_wave_index = if wave_count > 0 {
                (self.custom_wave_cursor % wave_count) as i32
            } else {
                -1
            };
            return frame_damage;
        }

        let mut completed = 0u32;
        let mut any_active = false;

        let Some(waves) = wave_actions(scene) else {
            return 0;
        };

        for wave in waves {
            if wave.done {
                completed += 1;
                continue;
            }
            any_active = true;
            for enemy in &wave.enemies {
                let handle_id = enemy.handle;
                if handle_id == 0 {
                    continue;
                }
                seen_handles.push(handle_id);
                match read_enemy_hp(enemy) {
                    Some(hp) => {
                        if hp > 0 {
                            alive_count += 1;
                        }
                        if let Some(&prev_hp) = self.hp_cache.get(&handle_id)
                            && hp < prev_hp
                        {
                            frame_damage += prev_hp - hp;
                        }
                        self.hp_cache.insert(handle_id, hp);
                    }
                    None => {
                        if let Some(prev_hp) = self.hp_cache.remove(&handle_id)
                            && prev_hp > 0
                        {
                            frame_damage += prev_hp;
                        }
                    }
                }
            }
        }

        let stale: Vec<u32> = self
            .hp_cache
            .keys()
            .filter(|k| !seen_handles.contains(k))
            .copied()
            .collect();
        for handle_id in stale {
            if let Some(prev_hp) = self.hp_cache.remove(&handle_id)
                && prev_hp > 0
            {
                frame_damage += prev_hp;
            }
        }

        self.enemies_alive = alive_count;
        self.waves_completed = completed;
        self.current_wave_index = if any_active { completed as i32 } else { -1 };
        frame_damage
    }

    fn check_player(&mut self) {
        if let Some(player) = get_player() {
            let curr_hp = player.get_health_player();
            if curr_hp < self.prev_player_hp {
                self.on_player_hit();
            }
            if curr_hp <= 0 && self.prev_player_hp > 0 {
                self.player_dead = true;
                self.game_over = true;
            }
            self.prev_player_hp = curr_hp;
        }
    }

    fn tick_timer(&mut self, dt: f32) -> bool {
        self.timer = (self.timer - dt / FRAMES_PER_SECOND).max(0.0);
        self.timer <= 0.0
    }

    fn tick(&mut self, scene: &Scene<'_>, dt: f32) -> bool {
        if self.game_over || !self.started {
            return false;
        }
        if self.tick_timer(dt) {
            return self.finish();
        }
        let raw_damage = self.poll_damage(scene);
        if raw_damage > 0 {
            let multiplied = (raw_damage as f32) * self.multiplier();
            self.score += multiplied as i32;
            self.total_damage_dealt += raw_damage as i64;
            self.gain_style(raw_damage);
        }
        self.check_player();
        self.drain_style(dt);
        if self.game_over {
            return self.finish();
        }
        false
    }
}

impl Default for ScoreFightState {
    fn default() -> Self {
        Self::new()
    }
}

struct WaveAction {
    done: bool,
    enemies: Vec<EntityHandle>,
}

pub(crate) fn arena_subphase() -> Subphase {
    Subphase {
        pg: SCORE_FIGHT_PHASE_GROUP as u32,
        name: SCORE_FIGHT_SUBPHASE.to_owned(),
    }
}

pub(crate) fn title_subphase() -> Subphase {
    Subphase {
        pg: TITLE_PHASE_GROUP,
        name: TITLE_SUBPHASE.to_owned(),
    }
}

pub(crate) fn is_phase_score_fight(group: i32, subphase: &str) -> bool {
    group == SCORE_FIGHT_PHASE_GROUP && subphase == SCORE_FIGHT_SUBPHASE
}

pub(crate) fn is_in_score_fight_phase(scene: &Scene<'_>) -> bool {
    let phase = PhaseRef::current(scene);
    is_phase_score_fight(phase.group(), phase.subphase_name())
}

fn read_enemy_hp(handle: &EntityHandle) -> Option<i32> {
    if handle.handle == 0 {
        return None;
    }
    let bab: Option<&BehaviorAppBase> = handle.get_behavior();
    bab.map(|b| b.health)
}

fn trial_stop_flags() -> STOP_FLAGS_BITS_0 {
    STOP_FLAGS_BITS_0::STP_PL
        | STOP_FLAGS_BITS_0::STP_EM
        | STOP_FLAGS_BITS_0::STP_ETCOBJ
        | STOP_FLAGS_BITS_0::STP_ESP
        | STOP_FLAGS_BITS_0::STP_SCR
        | STOP_FLAGS_BITS_0::STP_UI
        | STOP_FLAGS_BITS_0::STP_FILTER
        | STOP_FLAGS_BITS_0::STP_SHADOW
        | STOP_FLAGS_BITS_0::STP_SUBPL
        | STOP_FLAGS_BITS_0::STP_PL_KEY
        | STOP_FLAGS_BITS_0::STP_PL_MOVE_KEY
        | STOP_FLAGS_BITS_0::STP_PL_ATTACK_KEY
        | STOP_FLAGS_BITS_0::STP_IK
        | STOP_FLAGS_BITS_0::STP_PL_CAM_KEY
        | STOP_FLAGS_BITS_0::STP_TRIGGER
}

fn set_trial_freeze() {
    game_globals()
        .g_GameFlagSets
        .set_stop_flags(trial_stop_flags(), true);
    get_plugin_state()
        .trial_frozen
        .store(true, Ordering::Release);
}

pub(crate) fn clear_trial_freeze() {
    if get_plugin_state()
        .trial_frozen
        .swap(false, Ordering::AcqRel)
    {
        game_globals()
            .g_GameFlagSets
            .set_stop_flags(trial_stop_flags(), false);
    }
}

fn set_save_ban() {
    game_globals()
        .g_GameFlagSets
        .set_state_flags_1(STA_FLAGS_BITS_1::STA_SAVE_BAN, true);
    get_plugin_state()
        .save_banned
        .store(true, Ordering::Release);
}

pub(crate) fn clear_save_ban() {
    if get_plugin_state()
        .save_banned
        .swap(false, Ordering::AcqRel)
    {
        game_globals()
            .g_GameFlagSets
            .set_state_flags_1(STA_FLAGS_BITS_1::STA_SAVE_BAN, false);
    }
}

fn take_exit_requested() -> bool {
    get_plugin_state()
        .exit_requested
        .swap(false, Ordering::AcqRel)
}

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
    state.reset();
    let target = get_plugin_state()
        .return_phase
        .swap(None)
        .map(|saved| (*saved).clone())
        .unwrap_or_else(title_subphase);
    phase_jump(&target);
}

fn post_bgm(event: &CStr) {
    play_background_music(event, 0);
}

fn desired_combat_music_stage(
    current: MusicStage,
    timer: f32,
    round_duration: f32,
    rank: usize,
) -> MusicStage {
    let duration = round_duration.max(1.0);
    let elapsed = (duration - timer).max(0.0);
    let overdrive_timer = (duration * (80.0 / ROUND_DURATION_SECS)).min(80.0);
    let climax_elapsed = duration * (135.0 / ROUND_DURATION_SECS);
    let dynamic_elapsed = duration * (60.0 / ROUND_DURATION_SECS);
    let target = if timer <= overdrive_timer || rank >= TOP_RANK {
        MusicStage::Overdrive
    } else if elapsed >= climax_elapsed || rank >= 4 {
        MusicStage::Climax
    } else if elapsed >= dynamic_elapsed || rank >= 2 {
        MusicStage::Dynamic
    } else {
        MusicStage::Opening
    };
    if matches!(
        current,
        MusicStage::Opening | MusicStage::Dynamic | MusicStage::Climax | MusicStage::Overdrive
    ) {
        current.max(target)
    } else {
        target
    }
}

fn apply_music_stage(state: &mut ScoreFightState, stage: MusicStage) {
    if state.music_stage == stage {
        return;
    }
    state.music_stage = stage;
    let locked = get_plugin_state().music_locked.load(Ordering::Acquire);
    match stage {
        MusicStage::None => restore_arena_music(),
        MusicStage::Ready => {
            post_bgm(BGM_TRANSITION_IGNORE_ON);
            get_plugin_state()
                .music_locked
                .store(true, Ordering::Release);
            post_bgm(BGM_FX_ROBOT_ROOM);
            post_bgm(BGM_VOCAL_OFF);
            post_bgm(BGM_LAYER_QUIET);
            post_bgm(BGM_BATTLE_AB);
        }
        MusicStage::Opening => {
            if !locked {
                post_bgm(BGM_TRANSITION_IGNORE_ON);
                get_plugin_state()
                    .music_locked
                    .store(true, Ordering::Release);
                post_bgm(BGM_FX_ROBOT_ROOM);
                post_bgm(BGM_BATTLE_AB);
            }
            post_bgm(BGM_VOCAL_OFF);
            post_bgm(BGM_LAYER_MIDDLE);
        }
        MusicStage::Dynamic => {
            post_bgm(BGM_VOCAL_ON);
            post_bgm(BGM_LAYER_DYNAMIC);
        }
        MusicStage::Climax => {
            post_bgm(BGM_VOCAL_ON);
            post_bgm(BGM_BATTLE_C);
        }
        MusicStage::Overdrive => {
            post_bgm(BGM_VOCAL_ON);
            post_bgm(BGM_BATTLE_E_CHORUS);
        }
        MusicStage::Ended => {
            post_bgm(BGM_VOCAL_OFF);
            post_bgm(BGM_LAYER_QUIET);
            post_bgm(BGM_BATTLE_AB);
        }
    }
}

pub(crate) fn restore_arena_music() {
    if get_plugin_state()
        .music_locked
        .swap(false, Ordering::AcqRel)
    {
        post_bgm(BGM_TRANSITION_IGNORE_OFF);
        post_bgm(BGM_PHASE_CHANGE);
    }
}

fn is_external_pause_active() -> bool {
    let flags = &game_globals().g_GameFlagSets;
    flags.has_stop_flags(STOP_FLAGS_BITS_0::STP_GAME_UPDATE)
        || flags.has_state_flags(STA_FLAGS_BITS_0::STA_PAUSE)
}

fn is_combat_paused() -> bool {
    let flags = &game_globals().g_GameFlagSets;
    is_external_pause_active() || flags.has_stop_flags(STOP_FLAGS_BITS_0::STP_PL)
}

fn take_start_requested() -> bool {
    get_plugin_state()
        .start_requested
        .swap(false, Ordering::AcqRel)
}

fn clear_active_quest_state() {
    if has_scene_state(QUEST_ACTIVE_STATE) {
        clear_scene_state(QUEST_ACTIVE_STATE);
    }
}

fn wave_actions(scene: &Scene<'_>) -> Option<Vec<WaveAction>> {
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

fn apply_arena_floor_collision(chunk: &mut TerrainChunk) -> bool {
    if !chunk.has_collision() || !chunk.set_submesh_collision(ARENA_COLLISION_INTACT, true) {
        return false;
    }
    chunk.set_submesh_collision(ARENA_COLLISION_BROKEN_A, false);
    chunk.set_submesh_collision(ARENA_COLLISION_BROKEN_B, false);
    true
}

fn sync_arena_floor_collision(handles: &mut Vec<EntityHandle>) {
    if !handles.is_empty() {
        let mut all_ok = true;
        for handle in handles.iter() {
            let ok = handle
                .get_behavior_mut::<TerrainChunk>()
                .is_some_and(apply_arena_floor_collision);
            if !ok {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            return;
        }
    }
    handles.clear();
    for chunk in get_all_behaviors_mut::<TerrainChunk>() {
        if apply_arena_floor_collision(chunk) && !chunk.entity_info.is_null() {
            handles.push(chunk.get_entity_mut().handle);
        }
    }
}

pub(crate) fn arena_ring_position(slot: usize, total: usize) -> [f32; 3] {
    let radius = if total <= 3 {
        10.0
    } else if total <= 8 {
        14.0
    } else {
        17.0
    };
    let count = total.max(1) as f32;
    let angle = -FRAC_PI_2 + TAU * (slot as f32) / count;
    let x = (ARENA_CENTER_X + radius * angle.cos()).clamp(ARENA_MIN_X, ARENA_MAX_X);
    let z = (ARENA_CENTER_Z + radius * angle.sin()).clamp(ARENA_MIN_Z, ARENA_MAX_Z);
    [x, ARENA_FLOOR_Y, z]
}

fn yaw_towards_player(pos: [f32; 3]) -> f32 {
    let (target_x, target_z) = get_player()
        .map(|player| {
            let p = player.get_pos();
            (p.x, p.z)
        })
        .unwrap_or((ARENA_PLAYER_SPAWN_X, ARENA_PLAYER_SPAWN_Z));
    (target_x - pos[0]).atan2(target_z - pos[2])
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

fn tick_custom_waves(state: &mut ScoreFightState, dt: f32) {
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

    let mut all_loaded = true;
    for spec in &wave {
        if !game_globals()
            .g_ObjReadManager
            .is_loaded(spec.obj_id, spec.set_type as i32)
        {
            all_loaded = false;
            break;
        }
    }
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
        let yaw = yaw_towards_player(pos);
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

fn sync_enemy_stats(scene: &Scene<'_>, cfg: &ScoreFightConfig, state: &mut ScoreFightState) {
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

fn update_outside_arena_state(scene: &Scene<'_>) {
    let phase = PhaseRef::current(scene);
    let group = phase.group();
    let subphase = phase.subphase_name();
    if is_phase_score_fight(group, subphase) {
        return;
    }
    let plugin = get_plugin_state();
    if group == TITLE_PHASE_GROUP as i32 {
        plugin.return_phase.store(None);
        return;
    }
    let in_play = game_globals().SCENE_MANAGER.scene_state == MainSceneState::STATE_PLAY;
    if !in_play {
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
    let in_phase = is_in_score_fight_phase(scene);
    if !in_phase {
        update_outside_arena_state(scene);
        if before.is_idle() {
            return;
        }
    }
    let mut state = ScoreFightState::clone(&before);
    let scores_changed = run_score_fight_tick(scene, &mut state);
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

fn run_score_fight_tick(scene: &Scene<'_>, state: &mut ScoreFightState) -> bool {
    let in_phase = is_in_score_fight_phase(scene);
    state.in_arena = in_phase;

    if in_phase && show_hud() {
        play_sound(SOUND_SHOW);
    }

    if !in_phase {
        release_preloaded_objects();
        clear_trial_freeze();
        clear_save_ban();
        restore_arena_music();
        state.music_stage = MusicStage::None;
        prompt_hud::hide();
        clear_active_quest_state();
        take_start_requested();
        take_exit_requested();
        if state.started || state.game_over || state.enter_delay > 0.0 || state.custom_waves_active
        {
            state.reset();
        }
        return false;
    }

    let is_loading =
        game_globals().SCENE_MANAGER.scene_state == MainSceneState::STATE_LOADINGSCREEN;
    if is_loading {
        release_preloaded_objects();
        clear_trial_freeze();
        clear_save_ban();
        prompt_hud::hide();
        clear_active_quest_state();
        take_start_requested();
        take_exit_requested();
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

    set_save_ban();
    sync_arena_floor_collision(&mut state.arena_terrain_handles);

    if state.game_over {
        clear_active_quest_state();
        apply_music_stage(state, MusicStage::Ended);
        if take_exit_requested() {
            exit_arena(state);
            return false;
        }
        if take_start_requested() {
            release_preloaded_objects();
            clear_trial_freeze();
            prompt_hud::hide();
            state.reset();
            phase_jump(&arena_subphase());
        } else {
            set_trial_freeze();
            prompt_hud::show_restart();
        }
        return false;
    }

    let cfg = get_plugin_state().config.load();
    if !state.started {
        clear_active_quest_state();
        apply_music_stage(state, MusicStage::Ready);
        state.round_duration = cfg.round_duration_secs;
        state.timer = cfg.round_duration_secs;
        if take_exit_requested() {
            exit_arena(state);
            return false;
        }
        if take_start_requested() {
            clear_trial_freeze();
            prompt_hud::hide();
            state.round_duration = cfg.round_duration_secs;
            state.timer = cfg.round_duration_secs;
            state.started = true;
            if cfg.has_custom_waves() {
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
            }
        }
        return false;
    }

    clear_trial_freeze();
    take_start_requested();
    take_exit_requested();
    if is_combat_paused() {
        return false;
    }
    let dt = scene_time_scale();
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

#[cfg(test)]
mod tests {
    use std::fs::read;
    use std::path::Path;

    use nams_sdk::binary_files::bxm_parser::BxmNode;
    use nams_sdk::binary_files::dat_parser::DatImage;
    use nams_sdk::binary_files::yax::YaxTree;
    use nams_sdk::progress::scenestate::crc32;

    use super::{
        ARENA_MAX_X, ARENA_MAX_Z, ARENA_MIN_X, ARENA_MIN_Z, FRAMES_PER_SECOND, MusicStage,
        RANK_MULTIPLIERS, ROUND_DURATION_SECS, STYLE_AFTER_HIT, STYLE_AFTER_RANK_DOWN,
        STYLE_AFTER_RANK_UP, ScoreFightState, TOP_RANK, arena_ring_position,
        desired_combat_music_stage, trial_stop_flags,
    };

    #[test]
    fn multiplier_tracks_rank_bounds() {
        let mut state = ScoreFightState::new();
        for (rank, expected) in RANK_MULTIPLIERS.iter().enumerate() {
            state.rank = rank;
            assert!((state.multiplier() - expected).abs() < f32::EPSILON);
        }
        state.rank = TOP_RANK + 5;
        assert!((state.multiplier() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn style_gain_ranks_up_and_clamps_at_top_rank() {
        let mut state = ScoreFightState::new();
        state.gain_style(400);
        assert_eq!(state.rank, 1);
        assert!((state.style - STYLE_AFTER_RANK_UP).abs() < 1e-4);

        state.rank = TOP_RANK;
        state.style = 0.9;
        state.gain_style(5000);
        assert_eq!(state.rank, TOP_RANK);
        assert!((state.style - 1.0).abs() < 1e-4);
    }

    #[test]
    fn style_drain_ranks_down_and_floors_at_zero() {
        let mut state = ScoreFightState::new();
        state.rank = 1;
        state.style = 0.0005;
        state.drain_style(FRAMES_PER_SECOND);
        assert_eq!(state.rank, 0);
        assert!((state.style - STYLE_AFTER_RANK_DOWN).abs() < 1e-4);

        state.rank = 0;
        state.style = 0.0;
        state.drain_style(FRAMES_PER_SECOND);
        assert_eq!(state.rank, 0);
        assert!((state.style - 0.0).abs() < 1e-4);
    }

    #[test]
    fn player_hit_drops_rank_and_caps_style() {
        let mut state = ScoreFightState::new();
        state.rank = 3;
        state.style = 0.85;
        state.on_player_hit();
        assert_eq!(state.rank, 2);
        assert!((state.style - STYLE_AFTER_HIT).abs() < 1e-4);

        state.rank = 0;
        state.style = 0.2;
        state.on_player_hit();
        assert_eq!(state.rank, 0);
        assert!((state.style - 0.2).abs() < 1e-4);
    }

    #[test]
    fn update_high_scores_orders_top_three_and_reports_change() {
        let mut state = ScoreFightState::new();
        state.score = 1000;
        assert!(state.update_high_scores());
        assert_eq!(state.high_scores, [1000, 0, 0]);

        state.score = 3000;
        assert!(state.update_high_scores());
        assert_eq!(state.high_scores, [3000, 1000, 0]);

        state.score = 2000;
        assert!(state.update_high_scores());
        assert_eq!(state.high_scores, [3000, 2000, 1000]);

        state.score = 500;
        assert!(!state.update_high_scores());
        assert_eq!(state.high_scores, [3000, 2000, 1000]);
    }

    #[test]
    fn finish_marks_new_record_when_beating_top_score() {
        let mut state = ScoreFightState::new();
        state.high_scores = [2000, 1000, 500];
        state.score = 2500;
        assert!(state.finish());
        assert!(state.game_over);
        assert!(state.new_record);
        assert_eq!(state.high_scores, [2500, 2000, 1000]);
    }

    #[test]
    fn quest_dat_contains_groups_list_and_script() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dat = read(root.join("data/quest/score_fight__arena.dat"))
            .expect("score_fight__arena.dat should exist");
        let parsed = DatImage::parse(&dat).expect("score_fight__arena.dat should parse");
        let pak = parsed
            .get("score_fight__arena_hap.pak")
            .expect("score_fight__arena_hap.pak should exist");
        assert!(pak.len() >= 28);
        let uncompressed = u32::from_le_bytes(pak[4..8].try_into().unwrap()) as usize;
        let first_offset = u32::from_le_bytes(pak[8..12].try_into().unwrap()) as usize;
        let second_offset = u32::from_le_bytes(pak[20..24].try_into().unwrap()) as usize;
        assert_eq!((first_offset - 4) % 12, 0);
        assert_eq!((first_offset - 4) / 12, 2);
        assert!(uncompressed > 0 && uncompressed <= second_offset - first_offset);
        let tree = YaxTree::parse(&pak[first_offset..first_offset + uncompressed])
            .expect("quest group tree YAX should parse");
        assert!(!tree.roots.is_empty());

        let script = parsed
            .get("score_fight__arena_5c0f0001_scp.bin")
            .expect("compiled NPC script should be baked into quest DAT");
        assert!(script.starts_with(b"RITE"));
    }

    #[test]
    fn round_timer_starts_full_and_expires() {
        let mut state = ScoreFightState::new();
        assert!((state.timer - ROUND_DURATION_SECS).abs() < f32::EPSILON);
        assert!(!state.tick_timer(FRAMES_PER_SECOND));
        assert!((state.timer - (ROUND_DURATION_SECS - 1.0)).abs() < 1e-4);
        assert!(state.tick_timer(ROUND_DURATION_SECS * FRAMES_PER_SECOND));
        assert!((state.timer - 0.0).abs() < f32::EPSILON);
    }

    #[test]
    fn phase_dat_contains_subphase_and_arena_lists() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let dat = read(root.join("data/phe/pe10.dat")).expect("pe10.dat should exist");
        let parsed = DatImage::parse(&dat).expect("pe10.dat should parse");

        let sub_bytes = parsed
            .get("pe10_sub.bxm")
            .expect("pe10_sub.bxm should exist");
        let sub_bxm = BxmNode::from_bytes(sub_bytes).expect("pe10_sub.bxm should parse");
        let sub = sub_bxm.child("SubPhase").expect("SubPhase child");
        assert_eq!(sub.child("Name").and_then(BxmNode::text), Some("score_fight"));
        assert_eq!(sub.child("RoomNo").and_then(BxmNode::text), Some("r001"));

        let pak = parsed
            .get("pe10_hap.pak")
            .expect("pe10_hap.pak should exist");
        assert!(pak.len() >= 40);
        let uncompressed = u32::from_le_bytes(pak[4..8].try_into().unwrap()) as usize;
        let first_offset = u32::from_le_bytes(pak[8..12].try_into().unwrap()) as usize;
        let second_offset = u32::from_le_bytes(pak[20..24].try_into().unwrap()) as usize;
        assert_eq!((first_offset - 4) % 12, 0);
        assert_eq!((first_offset - 4) / 12, 3);
        assert!(uncompressed > 0 && uncompressed <= second_offset - first_offset);
        let tree = YaxTree::parse(&pak[first_offset..first_offset + uncompressed])
            .expect("pe10 group tree YAX should parse");
        let count = tree
            .roots
            .iter()
            .find(|n| n.is("count"))
            .and_then(|n| n.number())
            .expect("pe10 group count");
        assert!(count >= 2);

        assert_eq!(crc32("pe10") & 0xefff_ffff, 0xe4e3_4155);
        assert_eq!(crc32("score_fight"), 0x98e6_88de);
        assert_eq!(crc32("score_fight__arena/RUN_2"), 0x1de8_8eed);
    }

    #[test]
    fn trial_stop_flags_match_expected_mask() {
        assert_eq!(u32::from(trial_stop_flags()), 0x7fff_0000);
    }

    #[test]
    fn music_stage_escalates_with_time_and_rank_monotonically() {
        assert_eq!(
            desired_combat_music_stage(MusicStage::Ready, 300.0, 300.0, 0),
            MusicStage::Opening
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Opening, 240.0, 300.0, 0),
            MusicStage::Dynamic
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Opening, 290.0, 300.0, 2),
            MusicStage::Dynamic
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Dynamic, 165.0, 300.0, 0),
            MusicStage::Climax
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Dynamic, 290.0, 300.0, 4),
            MusicStage::Climax
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Climax, 80.0, 300.0, 0),
            MusicStage::Overdrive
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Opening, 290.0, 300.0, TOP_RANK),
            MusicStage::Overdrive
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Climax, 290.0, 300.0, 0),
            MusicStage::Climax
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Overdrive, 290.0, 300.0, 0),
            MusicStage::Overdrive
        );
    }

    #[test]
    fn arena_ring_positions_stay_within_factory_bounds() {
        for total in [1usize, 3, 6, 12] {
            for slot in 0..total {
                let pos = arena_ring_position(slot, total);
                assert!(pos[0] >= ARENA_MIN_X && pos[0] <= ARENA_MAX_X);
                assert!(pos[2] >= ARENA_MIN_Z && pos[2] <= ARENA_MAX_Z);
                assert!(pos[1].is_finite());
            }
        }
    }

    #[test]
    fn music_stage_scales_with_custom_duration() {
        assert_eq!(
            desired_combat_music_stage(MusicStage::Ready, 60.0, 60.0, 0),
            MusicStage::Opening
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Opening, 48.0, 60.0, 0),
            MusicStage::Dynamic
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Dynamic, 33.0, 60.0, 0),
            MusicStage::Climax
        );
        assert_eq!(
            desired_combat_music_stage(MusicStage::Climax, 16.0, 60.0, 0),
            MusicStage::Overdrive
        );
    }
}
