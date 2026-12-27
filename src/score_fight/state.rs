//! Per-round scoring state, style rank progression, countdown timer, and damage polling.

use std::collections::{HashMap, HashSet};

use nams_sdk::get_player;
use nams_sdk::threads::Scene;
use nams_sdk::types::cModel::Behavior::BAB::BehaviorAppBase;
use nams_sdk::types::cModel::Entity::EntityHandle;

use crate::config::{CustomEnemySpec, ScoreFightConfig};

use super::arena::{FRAMES_PER_SECOND, MusicStage, ROUND_DURATION_SECS};
use super::waves::wave_actions;

pub(crate) const TOP_RANK: usize = 6;
pub(crate) const RANK_MULTIPLIERS: [f32; 7] = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
const STYLE_DAMAGE_PER_RANK: [f32; 7] = [400.0, 600.0, 800.0, 1000.0, 1300.0, 1600.0, 2000.0];
const STYLE_DRAIN_PER_SECOND: [f32; 7] = [0.0, 0.06, 0.08, 0.1, 0.13, 0.16, 0.2];
const STYLE_AFTER_RANK_UP: f32 = 0.15;
const STYLE_AFTER_RANK_DOWN: f32 = 0.6;
const STYLE_AFTER_HIT: f32 = 0.3;

#[derive(Clone)]
pub(crate) struct ScoreFightState {
    /// Current round score accumulated from multiplied enemy damage.
    pub(crate) score: i32,
    /// Current style rank index (`0` = D through `6` = SSS).
    pub(crate) rank: usize,
    /// Progress (`0.0..=1.0`) toward the next style rank.
    pub(crate) style: f32,
    /// True once the round has ended by timer expiry or player death.
    pub(crate) game_over: bool,
    /// True after the player confirms Start and combat is running.
    pub(crate) started: bool,
    /// True when the round ended because player HP dropped to `0`.
    pub(crate) player_dead: bool,
    /// True when the finished round score beat the previous `#1` high score.
    pub(crate) new_record: bool,
    /// True while the active phase is `pe10 / score_fight`.
    pub(crate) in_arena: bool,
    /// Remaining countdown time in seconds.
    pub(crate) timer: f32,
    /// Configured total round length in seconds for the active round.
    pub(crate) round_duration: f32,
    /// Elapsed settle time in seconds after entering the arena before freezing on the Start prompt.
    pub(crate) enter_delay: f32,
    /// Last BGM escalation stage sent to Wwise.
    pub(crate) music_stage: MusicStage,
    /// Persistent top-3 high scores in descending order.
    pub(crate) high_scores: [i32; 3],
    /// Last observed HP per enemy entity handle ID for frame-to-frame damage deltas.
    pub(crate) hp_cache: HashMap<u32, i32>,
    /// Enemy entity handle IDs that already received configured level and HP scaling.
    pub(crate) level_synced: HashSet<u32>,
    /// Cached Factory terrain chunk handles whose floor submesh collision was toggled.
    pub(crate) arena_terrain_handles: Vec<EntityHandle>,
    /// True when spawning Ruby-defined custom waves instead of the baked HAP waves.
    pub(crate) custom_waves_active: bool,
    /// Snapshot of ordered custom waves (`wave 1`, `wave 2`, ...) active for this round.
    pub(crate) custom_waves_plan: Vec<Vec<CustomEnemySpec>>,
    /// Index into `custom_waves_plan` (wrapped with `%` to loop waves).
    pub(crate) custom_wave_cursor: usize,
    /// True while waiting for `g_ObjReadManager` to finish loading the next custom wave.
    pub(crate) custom_wave_loading: bool,
    /// Seconds spent waiting on `g_ObjReadManager` for the current custom wave.
    pub(crate) custom_wave_load_wait: f32,
    /// Live entity handles spawned for the currently active custom wave.
    pub(crate) custom_wave_enemies: Vec<EntityHandle>,
    /// Last `ScoreFightConfig` applied during combat, used to detect live Ruby edits.
    pub(crate) applied_config: ScoreFightConfig,
    /// Player HP on the previous tick, used to detect hits and death.
    pub(crate) prev_player_hp: i32,
    /// Number of waves cleared in the current round.
    pub(crate) waves_completed: u32,
    /// Unmultiplied cumulative enemy damage dealt in the current round.
    pub(crate) total_damage_dealt: i64,
    /// Count of tracked wave enemies currently above `0` HP.
    pub(crate) enemies_alive: u32,
    /// Zero-based index of the active wave, or `-1` when no wave is active.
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
            applied_config: ScoreFightConfig::default(),
            prev_player_hp: 0,
            waves_completed: 0,
            total_damage_dealt: 0,
            enemies_alive: 0,
            current_wave_index: -1,
        }
    }

    pub(crate) fn is_idle(&self) -> bool {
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

    fn record_enemy_hp(
        &mut self,
        enemy: &EntityHandle,
        seen_handles: &mut Vec<u32>,
        alive_count: &mut u32,
        frame_damage: &mut i32,
    ) {
        let handle_id = enemy.handle;
        if handle_id == 0 {
            return;
        }
        seen_handles.push(handle_id);
        let hp = enemy
            .get_behavior::<BehaviorAppBase>()
            .map(|b| b.health);
        match hp {
            Some(hp) => {
                if hp > 0 {
                    *alive_count += 1;
                }
                if let Some(&prev_hp) = self.hp_cache.get(&handle_id)
                    && hp < prev_hp
                {
                    *frame_damage += prev_hp - hp;
                }
                self.hp_cache.insert(handle_id, hp);
            }
            None => {
                if let Some(prev_hp) = self.hp_cache.remove(&handle_id)
                    && prev_hp > 0
                {
                    *frame_damage += prev_hp;
                }
            }
        }
    }

    fn flush_stale_hp(&mut self, seen_handles: &[u32], frame_damage: &mut i32) {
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
                *frame_damage += prev_hp;
            }
        }
    }

    fn poll_damage(&mut self, scene: &Scene<'_>) -> i32 {
        let mut frame_damage = 0i32;
        let mut seen_handles = Vec::new();
        let mut alive_count = 0u32;

        if self.custom_waves_active {
            let enemies = self.custom_wave_enemies.clone();
            for enemy in &enemies {
                self.record_enemy_hp(enemy, &mut seen_handles, &mut alive_count, &mut frame_damage);
            }
            self.flush_stale_hp(&seen_handles, &mut frame_damage);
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

        let Some(waves) = wave_actions(scene) else {
            return 0;
        };
        let mut completed = 0u32;
        let mut any_active = false;
        for wave in waves {
            if wave.done {
                completed += 1;
                continue;
            }
            any_active = true;
            for enemy in &wave.enemies {
                self.record_enemy_hp(enemy, &mut seen_handles, &mut alive_count, &mut frame_damage);
            }
        }
        self.flush_stale_hp(&seen_handles, &mut frame_damage);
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

    pub(crate) fn tick(&mut self, scene: &Scene<'_>, dt: f32) -> bool {
        if self.game_over || !self.started {
            return false;
        }
        self.timer = (self.timer - dt / FRAMES_PER_SECOND).max(0.0);
        if self.timer <= 0.0 {
            return self.finish();
        }
        let raw_damage = self.poll_damage(scene);
        if raw_damage > 0 {
            let mult = RANK_MULTIPLIERS.get(self.rank).copied().unwrap_or(1.0);
            self.score += ((raw_damage as f32) * mult) as i32;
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
