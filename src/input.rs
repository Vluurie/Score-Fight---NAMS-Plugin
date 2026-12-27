//! Controller and keyboard input handling for the arena start and restart prompts.

use std::sync::atomic::{AtomicBool, Ordering};

use nams_sdk::input::{GamePadButton, GamepadInput, KeyboardInput};
use nams_sdk::threads::Update;
use nams_sdk::types::Hw::KeyCode;

use crate::get_plugin_state;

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

pub(crate) fn on_input(update: &mut Update) {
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
