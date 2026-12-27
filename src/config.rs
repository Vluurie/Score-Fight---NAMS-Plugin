use std::collections::BTreeMap;

use nams_sdk::entities::eObj;
use nams_sdk::services::{ScriptReturn, ScriptValue, host_services};

use crate::get_plugin_state;
use crate::score_fight::ROUND_DURATION_SECS;

const MODULE: &str = "ScoreFight";
const MIN_DEFENSE: f32 = 0.01;
const MIN_HP_SCALE: f32 = 0.01;
const MIN_DURATION_SECS: f32 = 5.0;
const MAX_DURATION_SECS: f32 = 3600.0;
const MAX_ENEMY_LEVEL: i32 = 99;
const MAX_ENEMIES_PER_CALL: i64 = 32;

const REGISTERED_METHODS: &[&str] = &[
    "reset_config",
    "set_player_attack",
    "set_player_defense",
    "set_enemy_attack",
    "set_enemy_defense",
    "set_enemy_hp",
    "set_enemy_level",
    "set_round_duration",
    "clear_waves",
    "use_default_waves",
    "add_enemy",
    "add_enemy_variant",
    "add_enemy_at",
    "in_arena",
    "score",
    "wave",
    "timer",
    "rank",
];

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
    pub(crate) fn has_custom_waves(&self) -> bool {
        self.use_custom_waves && !self.custom_waves.is_empty()
    }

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

pub(crate) fn parse_enemy_obj(name: &str) -> Option<eObj> {
    eObj::from_name(name.trim())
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
    let Some(obj_id) = parse_enemy_obj(obj_name) else {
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

fn update_config(mut apply: impl FnMut(&mut ScoreFightConfig) -> bool) -> ScriptReturn {
    let mut ok = false;
    get_plugin_state().config.rcu(|current| {
        let mut next = ScoreFightConfig::clone(current);
        ok = apply(&mut next);
        next
    });
    ScriptReturn::Bool(ok)
}

fn arg_f32(arg: Option<&ScriptValue>) -> Option<f32> {
    let val = arg?.as_float()? as f32;
    val.is_finite().then_some(val)
}

fn arg_i64(arg: Option<&ScriptValue>) -> Option<i64> {
    arg?.as_int()
}

pub(crate) fn register_ruby_api() {
    let script = &host_services().script;

    script.register_module_function(MODULE, "reset_config", 0, |_| {
        get_plugin_state().config.rcu(|_| ScoreFightConfig::default());
        ScriptReturn::Bool(true)
    });

    script.register_module_function(MODULE, "set_player_attack", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.player_attack = value.max(0.0);
            true
        })
    });

    script.register_module_function(MODULE, "set_player_defense", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.player_defense = value.max(MIN_DEFENSE);
            true
        })
    });

    script.register_module_function(MODULE, "set_enemy_attack", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_attack = value.max(0.0);
            true
        })
    });

    script.register_module_function(MODULE, "set_enemy_defense", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_defense = value.max(MIN_DEFENSE);
            true
        })
    });

    script.register_module_function(MODULE, "set_enemy_hp", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_hp_scale = value.max(MIN_HP_SCALE);
            true
        })
    });

    script.register_module_function(MODULE, "set_enemy_level", 1, |args| {
        let Some(value) = arg_i64(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_level = value.clamp(0, MAX_ENEMY_LEVEL as i64) as i32;
            true
        })
    });

    script.register_module_function(MODULE, "set_round_duration", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.round_duration_secs = value.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
            true
        })
    });

    script.register_module_function(MODULE, "clear_waves", 0, |_| {
        update_config(|cfg| {
            cfg.use_custom_waves = true;
            cfg.custom_waves.clear();
            true
        })
    });

    script.register_module_function(MODULE, "use_default_waves", 0, |_| {
        update_config(|cfg| {
            cfg.use_custom_waves = false;
            cfg.custom_waves.clear();
            true
        })
    });

    script.register_module_function(MODULE, "add_enemy", 3, |args| {
        let (Some(wave), Some(obj_name), Some(count)) = (
            arg_i64(args.first()),
            args.get(1).and_then(ScriptValue::as_str),
            arg_i64(args.get(2)),
        ) else {
            return ScriptReturn::Bool(false);
        };
        let owned = obj_name.to_owned();
        update_config(|cfg| add_enemy_entry(cfg, wave, &owned, count, 0, None))
    });

    script.register_module_function(MODULE, "add_enemy_variant", 4, |args| {
        let (Some(wave), Some(obj_name), Some(count), Some(set_type)) = (
            arg_i64(args.first()),
            args.get(1).and_then(ScriptValue::as_str),
            arg_i64(args.get(2)),
            arg_i64(args.get(3)),
        ) else {
            return ScriptReturn::Bool(false);
        };
        let owned = obj_name.to_owned();
        update_config(|cfg| add_enemy_entry(cfg, wave, &owned, count, set_type, None))
    });

    script.register_module_function(MODULE, "add_enemy_at", 6, |args| {
        let (Some(wave), Some(obj_name), Some(x), Some(y), Some(z), Some(set_type)) = (
            arg_i64(args.first()),
            args.get(1).and_then(ScriptValue::as_str),
            arg_f32(args.get(2)),
            arg_f32(args.get(3)),
            arg_f32(args.get(4)),
            arg_i64(args.get(5)),
        ) else {
            return ScriptReturn::Bool(false);
        };
        let owned = obj_name.to_owned();
        update_config(|cfg| add_enemy_entry(cfg, wave, &owned, 1, set_type, Some([x, y, z])))
    });

    script.register_module_function(MODULE, "in_arena", 0, |_| {
        ScriptReturn::Bool(get_plugin_state().state.load().in_arena)
    });

    script.register_module_function(MODULE, "score", 0, |_| {
        ScriptReturn::Int(get_plugin_state().state.load().score as i64)
    });

    script.register_module_function(MODULE, "wave", 0, |_| {
        let state = get_plugin_state().state.load();
        let current = if state.started {
            (state.waves_completed as i64) + 1
        } else {
            0
        };
        ScriptReturn::Int(current)
    });

    script.register_module_function(MODULE, "timer", 0, |_| {
        ScriptReturn::Float(get_plugin_state().state.load().timer as f64)
    });

    script.register_module_function(MODULE, "rank", 0, |_| {
        ScriptReturn::Int(get_plugin_state().state.load().rank as i64)
    });
}

pub(crate) fn unregister_ruby_api() {
    let script = &host_services().script;
    for name in REGISTERED_METHODS {
        script.unregister_module_function(MODULE, name);
    }
}

#[cfg(test)]
mod tests {
    use std::fs::read_to_string;
    use std::path::Path;

    use nams_sdk::entities::eObj;

    use super::{ScoreFightConfig, add_enemy_entry, parse_enemy_obj};
    use crate::score_fight::ROUND_DURATION_SECS;

    #[test]
    fn defaults_match_baseline_round() {
        let cfg = ScoreFightConfig::default();
        assert!((cfg.player_attack - 1.0).abs() < f32::EPSILON);
        assert!((cfg.player_defense - 1.0).abs() < f32::EPSILON);
        assert!((cfg.enemy_attack - 1.0).abs() < f32::EPSILON);
        assert!((cfg.enemy_defense - 1.0).abs() < f32::EPSILON);
        assert!((cfg.enemy_hp_scale - 1.0).abs() < f32::EPSILON);
        assert_eq!(cfg.enemy_level, 0);
        assert!((cfg.round_duration_secs - ROUND_DURATION_SECS).abs() < f32::EPSILON);
        assert!(!cfg.has_custom_waves());
    }

    #[test]
    fn damage_scaling_handles_attack_defense_and_bounds() {
        let mut cfg = ScoreFightConfig::default();
        assert_eq!(cfg.scale_enemy_damage(0), 0);
        assert_eq!(cfg.scale_enemy_damage(-5), -5);
        assert_eq!(cfg.scale_enemy_damage(100), 100);

        cfg.player_attack = 2.0;
        cfg.enemy_defense = 4.0;
        assert_eq!(cfg.scale_enemy_damage(100), 50);

        cfg.player_attack = 0.0;
        assert_eq!(cfg.scale_enemy_damage(100), 0);

        cfg.player_attack = 0.01;
        cfg.enemy_defense = 100.0;
        assert_eq!(cfg.scale_enemy_damage(1), 1);

        cfg.enemy_attack = 1.5;
        cfg.player_defense = 0.5;
        assert_eq!(cfg.scale_player_damage(40), 120);
    }

    #[test]
    fn hp_scaling_and_target_level_respect_config() {
        let mut cfg = ScoreFightConfig::default();
        assert_eq!(cfg.scale_enemy_max_hp(500), 500);
        assert_eq!(cfg.scale_enemy_max_hp(0), 0);
        cfg.enemy_hp_scale = 2.5;
        assert_eq!(cfg.scale_enemy_max_hp(400), 1000);
        cfg.enemy_hp_scale = 0.001;
        assert_eq!(cfg.scale_enemy_max_hp(10), 1);

        assert_eq!(cfg.target_enemy_level(42), 42);
        assert_eq!(cfg.target_enemy_level(0), 1);
        assert_eq!(cfg.target_enemy_level(120), 99);
        cfg.enemy_level = 60;
        assert_eq!(cfg.target_enemy_level(10), 60);
    }

    #[test]
    fn parse_enemy_obj_accepts_case_and_rejects_invalid_ids() {
        assert_eq!(parse_enemy_obj("em0000"), Some(eObj::em0000));
        assert_eq!(parse_enemy_obj(" EM0010 "), Some(eObj::em0010));
        assert_eq!(parse_enemy_obj("bad"), None);
        assert_eq!(parse_enemy_obj("zz9999"), None);
    }

    #[test]
    fn add_enemy_entry_orders_waves_and_validates_inputs() {
        let mut cfg = ScoreFightConfig::default();
        assert!(!add_enemy_entry(&mut cfg, 0, "em0000", 1, 0, None));
        assert!(!add_enemy_entry(&mut cfg, 1, "em0000", 0, 0, None));
        assert!(!add_enemy_entry(&mut cfg, 1, "invalid", 1, 0, None));
        assert!(!add_enemy_entry(
            &mut cfg,
            1,
            "em0000",
            1,
            0,
            Some([f32::NAN, 0.0, 0.0])
        ));
        assert!(!cfg.has_custom_waves());

        assert!(add_enemy_entry(&mut cfg, 3, "em0040", 1, 2, Some([-648.0, 0.5, 451.0])));
        assert!(add_enemy_entry(&mut cfg, 1, "em0000", 2, 0, None));
        assert!(cfg.has_custom_waves());

        let waves = cfg.ordered_custom_waves();
        assert_eq!(waves.len(), 2);
        assert_eq!(waves[0].len(), 2);
        assert_eq!(waves[0][0].obj_id, eObj::em0000);
        assert_eq!(waves[0][0].pos, None);
        assert_eq!(waves[1].len(), 1);
        assert_eq!(waves[1][0].obj_id, eObj::em0040);
        assert_eq!(waves[1][0].set_type, 2);
        assert_eq!(waves[1][0].pos, Some([-648.0, 0.5, 451.0]));
    }

    #[test]
    fn shipped_ruby_config_and_manifest_exist() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let toml = read_to_string(root.join("entities/scripts.toml"))
            .expect("entities/scripts.toml should exist");
        assert!(toml.contains("[[mod_script]]"));
        assert!(toml.contains("scripts/score_fight_config.rb"));

        let ruby = read_to_string(root.join("scripts/score_fight_config.rb"))
            .expect("scripts/score_fight_config.rb should exist");
        assert!(ruby.contains("defined?(ScoreFight)"));
        assert!(ruby.contains("ScoreFight.reset_config"));
    }
}
