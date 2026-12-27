//! Arena phase constants, trial freeze flags, save ban, floor collision, pause checks, and BGM stages.

use std::ffi::CStr;
use std::sync::atomic::Ordering;

use nams_sdk::audio::sound::play_background_music;
use nams_sdk::entities::{TerrainChunk, get_all_behaviors_mut};
use nams_sdk::game_globals;
use nams_sdk::progress::scenestate::{clear_scene_state, has_scene_state};
use nams_sdk::types::cModel::Entity::EntityHandle;
use nams_sdk::types::lib::Game::{STA_FLAGS_BITS_0, STA_FLAGS_BITS_1, STOP_FLAGS_BITS_0};

use crate::get_plugin_state;

use super::state::{ScoreFightState, TOP_RANK};

pub(crate) const SCORE_FIGHT_PHASE_GROUP: i32 = 0xe10;
pub(crate) const SCORE_FIGHT_SUBPHASE: &str = "score_fight";
pub(crate) const QUEST_REQ_STATE: &str = "score_fight__arena/REQ";
pub(crate) const QUEST_RUN_STATE: &str = "score_fight__arena/RUN_1";
pub(crate) const QUEST_ACTIVE_STATE: &str = "score_fight__arena/RUN_2";
pub(crate) const TITLE_PHASE_GROUP: u32 = 0xF00;
pub(crate) const TITLE_SUBPHASE: &str = "START";
pub(crate) const RESISTANCE_CAMP_ROOM: u32 = 0x110;
pub(crate) const FRAMES_PER_SECOND: f32 = 60.0;
pub(crate) const ROUND_DURATION_SECS: f32 = 300.0;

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

pub(crate) fn is_score_fight_phase(group: i32, subphase: &str) -> bool {
    group == SCORE_FIGHT_PHASE_GROUP && subphase == SCORE_FIGHT_SUBPHASE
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

pub(crate) fn set_trial_freeze() {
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

pub(crate) fn set_save_ban() {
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

pub(crate) fn clear_active_quest_state() {
    if has_scene_state(QUEST_ACTIVE_STATE) {
        clear_scene_state(QUEST_ACTIVE_STATE);
    }
}

pub(crate) fn is_external_pause_active() -> bool {
    let flags = &game_globals().g_GameFlagSets;
    flags.has_stop_flags(STOP_FLAGS_BITS_0::STP_GAME_UPDATE)
        || flags.has_state_flags(STA_FLAGS_BITS_0::STA_PAUSE)
}

pub(crate) fn is_combat_paused() -> bool {
    is_external_pause_active()
        || game_globals()
            .g_GameFlagSets
            .has_stop_flags(STOP_FLAGS_BITS_0::STP_PL)
}

pub(crate) fn desired_combat_music_stage(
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

pub(crate) fn apply_music_stage(state: &mut ScoreFightState, stage: MusicStage) {
    if state.music_stage == stage {
        return;
    }
    state.music_stage = stage;
    let locked = get_plugin_state().music_locked.load(Ordering::Acquire);
    match stage {
        MusicStage::None => restore_arena_music(),
        MusicStage::Ready => {
            play_background_music(BGM_TRANSITION_IGNORE_ON, 0);
            get_plugin_state()
                .music_locked
                .store(true, Ordering::Release);
            play_background_music(BGM_FX_ROBOT_ROOM, 0);
            play_background_music(BGM_VOCAL_OFF, 0);
            play_background_music(BGM_LAYER_QUIET, 0);
            play_background_music(BGM_BATTLE_AB, 0);
        }
        MusicStage::Opening => {
            if !locked {
                play_background_music(BGM_TRANSITION_IGNORE_ON, 0);
                get_plugin_state()
                    .music_locked
                    .store(true, Ordering::Release);
                play_background_music(BGM_FX_ROBOT_ROOM, 0);
                play_background_music(BGM_BATTLE_AB, 0);
            }
            play_background_music(BGM_VOCAL_OFF, 0);
            play_background_music(BGM_LAYER_MIDDLE, 0);
        }
        MusicStage::Dynamic => {
            play_background_music(BGM_VOCAL_ON, 0);
            play_background_music(BGM_LAYER_DYNAMIC, 0);
        }
        MusicStage::Climax => {
            play_background_music(BGM_VOCAL_ON, 0);
            play_background_music(BGM_BATTLE_C, 0);
        }
        MusicStage::Overdrive => {
            play_background_music(BGM_VOCAL_ON, 0);
            play_background_music(BGM_BATTLE_E_CHORUS, 0);
        }
        MusicStage::Ended => {
            play_background_music(BGM_VOCAL_OFF, 0);
            play_background_music(BGM_LAYER_QUIET, 0);
            play_background_music(BGM_BATTLE_AB, 0);
        }
    }
}

pub(crate) fn restore_arena_music() {
    if get_plugin_state()
        .music_locked
        .swap(false, Ordering::AcqRel)
    {
        play_background_music(BGM_TRANSITION_IGNORE_OFF, 0);
        play_background_music(BGM_PHASE_CHANGE, 0);
    }
}

pub(crate) fn sync_arena_floor_collision(handles: &mut Vec<EntityHandle>) {
    let apply = |chunk: &mut TerrainChunk| {
        if !chunk.has_collision() || !chunk.set_submesh_collision(ARENA_COLLISION_INTACT, true) {
            return false;
        }
        chunk.set_submesh_collision(ARENA_COLLISION_BROKEN_A, false);
        chunk.set_submesh_collision(ARENA_COLLISION_BROKEN_B, false);
        true
    };
    if !handles.is_empty()
        && handles
            .iter()
            .all(|handle| handle.get_behavior_mut::<TerrainChunk>().is_some_and(apply))
    {
        return;
    }
    handles.clear();
    for chunk in get_all_behaviors_mut::<TerrainChunk>() {
        if apply(chunk) && !chunk.entity_info.is_null() {
            handles.push(chunk.get_entity_mut().handle);
        }
    }
}
