//! Runtime combat multipliers, round settings, and custom wave definitions.

use std::collections::BTreeMap;

use nams_sdk::entities::eObj;

use crate::score_fight::ROUND_DURATION_SECS;

mod ruby;

pub(crate) use ruby::{register_ruby_api, unregister_ruby_api};

pub(crate) const MIN_DEFENSE: f32 = 0.01;
pub(crate) const MIN_HP_SCALE: f32 = 0.01;
pub(crate) const MIN_DURATION_SECS: f32 = 5.0;
pub(crate) const MAX_DURATION_SECS: f32 = 3600.0;
pub(crate) const MAX_ENEMY_LEVEL: i32 = 99;
const MAX_ENEMIES_PER_CALL: i64 = 32;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CustomEnemySpec {
    pub(crate) obj_id: eObj,
    pub(crate) set_type: u32,
    pub(crate) pos: Option<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScoreFightConfig {
    pub(crate) player_attack: f32,
    pub(crate) player_defense: f32,
    pub(crate) enemy_attack: f32,
    pub(crate) enemy_defense: f32,
    pub(crate) enemy_hp_scale: f32,
    pub(crate) enemy_level: i32,
    pub(crate) round_duration_secs: f32,
    pub(crate) use_custom_waves: bool,
    pub(crate) custom_waves: BTreeMap<u32, Vec<CustomEnemySpec>>,
}

impl Default for ScoreFightConfig {
    fn default() -> Self {
        Self {
            player_attack: 1.0,
            player_defense: 1.0,
            enemy_attack: 1.0,
            enemy_defense: 1.0,
            enemy_hp_scale: 1.0,
            enemy_level: 0,
            round_duration_secs: ROUND_DURATION_SECS,
            use_custom_waves: false,
            custom_waves: BTreeMap::new(),
        }
    }
}

fn scale_damage(damage: i32, attack: f32, defense: f32) -> i32 {
    if damage <= 0 {
        return damage;
    }
    if attack <= 0.0 {
        return 0;
    }
    if (attack - 1.0).abs() <= f32::EPSILON && (defense - 1.0).abs() <= f32::EPSILON {
        return damage;
    }
    ((damage as f32) * (attack / defense))
        .round()
        .clamp(1.0, i32::MAX as f32) as i32
}

impl ScoreFightConfig {
    pub(crate) fn ordered_custom_waves(&self) -> Vec<Vec<CustomEnemySpec>> {
        self.custom_waves
            .values()
            .filter(|wave| !wave.is_empty())
            .cloned()
            .collect()
    }

    pub(crate) fn scale_enemy_damage(&self, damage: i32) -> i32 {
        scale_damage(damage, self.player_attack, self.enemy_defense)
    }

    pub(crate) fn scale_player_damage(&self, damage: i32) -> i32 {
        scale_damage(damage, self.enemy_attack, self.player_defense)
    }

    pub(crate) fn scale_enemy_max_hp(&self, base_max_hp: i32) -> i32 {
        if base_max_hp <= 0 {
            return base_max_hp;
        }
        if (self.enemy_hp_scale - 1.0).abs() <= f32::EPSILON {
            return base_max_hp;
        }
        ((base_max_hp as f32) * self.enemy_hp_scale)
            .round()
            .clamp(1.0, i32::MAX as f32) as i32
    }

    pub(crate) fn target_enemy_level(&self, player_level: i32) -> i32 {
        if self.enemy_level > 0 {
            self.enemy_level
        } else {
            player_level.clamp(1, MAX_ENEMY_LEVEL)
        }
    }
}

pub(crate) fn add_enemy_entry(
    cfg: &mut ScoreFightConfig,
    wave: i64,
    obj_name: &str,
    count: i64,
    set_type: i64,
    pos: Option<[f32; 3]>,
) -> bool {
    let Ok(wave_idx) = u32::try_from(wave) else {
        return false;
    };
    if wave_idx == 0 || count <= 0 {
        return false;
    }
    let Some(obj_id) = eObj::from_name(obj_name.trim()) else {
        return false;
    };
    if let Some([x, y, z]) = pos
        && (!x.is_finite() || !y.is_finite() || !z.is_finite())
    {
        return false;
    }
    let clamped_count = count.min(MAX_ENEMIES_PER_CALL) as usize;
    let clamped_set_type = set_type.clamp(0, u32::MAX as i64) as u32;
    cfg.use_custom_waves = true;
    let entries = cfg.custom_waves.entry(wave_idx).or_default();
    for _ in 0..clamped_count {
        entries.push(CustomEnemySpec {
            obj_id,
            set_type: clamped_set_type,
            pos,
        });
    }
    true
}
