//! Registers the ScoreFight Ruby module through host_services().script.

use nams_sdk::services::{ScriptReturn, ScriptValue, host_services};
use nams_sdk::tracing::{info, warn};

use crate::get_plugin_state;

use super::{
    MAX_DURATION_SECS, MAX_ENEMY_LEVEL, MIN_DEFENSE, MIN_DURATION_SECS, MIN_HP_SCALE,
    ScoreFightConfig, add_enemy_entry,
};

const MODULE: &str = "ScoreFight";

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

pub(crate) fn register_ruby_api() {
    let script = &host_services().script;
    let mut ok = 0usize;

    ok += usize::from(script.register_module_function(MODULE, "reset_config", 0, |_| {
        get_plugin_state().config.rcu(|_| ScoreFightConfig::default());
        info!("[score_fight] Ruby reset_config");
        ScriptReturn::Bool(true)
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_player_attack", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.player_attack = value.max(0.0);
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_player_defense", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.player_defense = value.max(MIN_DEFENSE);
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_enemy_attack", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_attack = value.max(0.0);
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_enemy_defense", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_defense = value.max(MIN_DEFENSE);
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_enemy_hp", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_hp_scale = value.max(MIN_HP_SCALE);
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_enemy_level", 1, |args| {
        let Some(value) = args.first().and_then(ScriptValue::as_int) else {
            return ScriptReturn::Bool(false);
        };
        update_config(|cfg| {
            cfg.enemy_level = value.clamp(0, MAX_ENEMY_LEVEL as i64) as i32;
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "set_round_duration", 1, |args| {
        let Some(value) = arg_f32(args.first()) else {
            return ScriptReturn::Bool(false);
        };
        let clamped = value.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
        let result = update_config(|cfg| {
            cfg.round_duration_secs = clamped;
            true
        });
        info!("[score_fight] Ruby set_round_duration({clamped}s)");
        result
    }));

    ok += usize::from(script.register_module_function(MODULE, "clear_waves", 0, |_| {
        update_config(|cfg| {
            cfg.use_custom_waves = true;
            cfg.custom_waves.clear();
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "use_default_waves", 0, |_| {
        update_config(|cfg| {
            cfg.use_custom_waves = false;
            cfg.custom_waves.clear();
            true
        })
    }));

    ok += usize::from(script.register_module_function(MODULE, "add_enemy", 3, |args| {
        let (Some(wave), Some(obj_name), Some(count)) = (
            args.first().and_then(ScriptValue::as_int),
            args.get(1).and_then(ScriptValue::as_str),
            args.get(2).and_then(ScriptValue::as_int),
        ) else {
            return ScriptReturn::Bool(false);
        };
        let owned = obj_name.to_owned();
        update_config(|cfg| add_enemy_entry(cfg, wave, &owned, count, 0, None))
    }));

    ok += usize::from(script.register_module_function(MODULE, "add_enemy_variant", 4, |args| {
        let (Some(wave), Some(obj_name), Some(count), Some(set_type)) = (
            args.first().and_then(ScriptValue::as_int),
            args.get(1).and_then(ScriptValue::as_str),
            args.get(2).and_then(ScriptValue::as_int),
            args.get(3).and_then(ScriptValue::as_int),
        ) else {
            return ScriptReturn::Bool(false);
        };
        let owned = obj_name.to_owned();
        update_config(|cfg| add_enemy_entry(cfg, wave, &owned, count, set_type, None))
    }));

    ok += usize::from(script.register_module_function(MODULE, "add_enemy_at", 6, |args| {
        let (Some(wave), Some(obj_name), Some(x), Some(y), Some(z), Some(set_type)) = (
            args.first().and_then(ScriptValue::as_int),
            args.get(1).and_then(ScriptValue::as_str),
            arg_f32(args.get(2)),
            arg_f32(args.get(3)),
            arg_f32(args.get(4)),
            args.get(5).and_then(ScriptValue::as_int),
        ) else {
            return ScriptReturn::Bool(false);
        };
        let owned = obj_name.to_owned();
        update_config(|cfg| add_enemy_entry(cfg, wave, &owned, 1, set_type, Some([x, y, z])))
    }));

    ok += usize::from(script.register_module_function(MODULE, "in_arena", 0, |_| {
        ScriptReturn::Bool(get_plugin_state().state.load().in_arena)
    }));

    ok += usize::from(script.register_module_function(MODULE, "score", 0, |_| {
        ScriptReturn::Int(get_plugin_state().state.load().score as i64)
    }));

    ok += usize::from(script.register_module_function(MODULE, "wave", 0, |_| {
        let state = get_plugin_state().state.load();
        let current = if state.started {
            (state.waves_completed as i64) + 1
        } else {
            0
        };
        ScriptReturn::Int(current)
    }));

    ok += usize::from(script.register_module_function(MODULE, "timer", 0, |_| {
        ScriptReturn::Float(get_plugin_state().state.load().timer as f64)
    }));

    ok += usize::from(script.register_module_function(MODULE, "rank", 0, |_| {
        ScriptReturn::Int(get_plugin_state().state.load().rank as i64)
    }));

    let total = REGISTERED_METHODS.len();
    info!("[score_fight] registered {ok}/{total} ScoreFight Ruby methods");
    if ok < total {
        warn!("[score_fight] {} ScoreFight Ruby methods failed to register", total - ok);
    }
}

pub(crate) fn unregister_ruby_api() {
    let script = &host_services().script;
    for name in REGISTERED_METHODS {
        script.unregister_module_function(MODULE, name);
    }
}
