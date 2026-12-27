//! Native localized start and restart prompt widget with live .uid.xml hot-reload.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use nams_sdk::arc_swap::ArcSwapOption;
use nams_sdk::services::host_services;
use nams_sdk::ui::core::{UIGroupMaskExt, get_current_language_suffix};
use nams_sdk::ui::{Handle, Tick, UIGroupMask, UiMut, Widget};

use crate::hud::{LayoutStamp, load_ui_layout, poll_due, ui_layout_stamp};

const WIDGET_NAME: &str = "score_fight_prompt";
const LAYOUT_FILE: &str = "score_fight_prompt.uid.xml";
const PROMPT_LAYER_ID: u32 = 1;
const OPEN_ANIM: i32 = 0;
const CLOSE_ANIM: i32 = 1;
const Z_ORDER: i32 = 101;
const RENDER_BUCKET: u32 = 66;

const LOCALIZED_PROMPTS: [(&str, [&str; 2]); 9] = [
    (
        "",
        [
            "START / ENTER: 開始   |   BACK / ESC: 終了",
            "START / ENTER: リスタート   |   BACK / ESC: 終了",
        ],
    ),
    (
        "_us",
        [
            "START / ENTER: PLAY   |   BACK / ESC: EXIT",
            "START / ENTER: RESTART   |   BACK / ESC: EXIT",
        ],
    ),
    (
        "_de",
        [
            "START / ENTER: START   |   BACK / ESC: VERLASSEN",
            "START / ENTER: NEUSTART   |   BACK / ESC: VERLASSEN",
        ],
    ),
    (
        "_fr",
        [
            "START / ENTRÉE: JOUER   |   BACK / ÉCHAP: QUITTER",
            "START / ENTRÉE: REJOUER   |   BACK / ÉCHAP: QUITTER",
        ],
    ),
    (
        "_es",
        [
            "START / ENTER: JUGAR   |   BACK / ESC: SALIR",
            "START / ENTER: REINICIAR   |   BACK / ESC: SALIR",
        ],
    ),
    (
        "_it",
        [
            "START / INVIO: GIOCA   |   BACK / ESC: ESCI",
            "START / INVIO: RIAVVIA   |   BACK / ESC: ESCI",
        ],
    ),
    (
        "_cn",
        [
            "START / ENTER: 开始   |   BACK / ESC: 退出",
            "START / ENTER: 重新开始   |   BACK / ESC: 退出",
        ],
    ),
    (
        "_tw",
        [
            "START / ENTER: 開始   |   BACK / ESC: 離開",
            "START / ENTER: 重新開始   |   BACK / ESC: 離開",
        ],
    ),
    (
        "_kr",
        [
            "START / ENTER: 시작   |   BACK / ESC: 나가기",
            "START / ENTER: 재시작   |   BACK / ESC: 나가기",
        ],
    ),
];

static PROMPT: ArcSwapOption<Handle<PromptHud>> = ArcSwapOption::const_empty();
static PROMPT_STAMP: ArcSwapOption<LayoutStamp> = ArcSwapOption::const_empty();
static PROMPT_LAST_CHECK_MS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn show_start() {
    show_prompt(0);
}

pub(crate) fn show_restart() {
    show_prompt(1);
}

pub(crate) fn hide() {
    if let Some(handle) = PROMPT.load_full().filter(|h| h.is_open()) {
        let _ = handle.update(|prompt| prompt.close_requested = true);
    }
}

pub(crate) fn close() {
    PROMPT_STAMP.store(None);
    if let Some(handle) = PROMPT.swap(None)
        && handle.is_open()
    {
        handle.close();
    }
}

fn show_prompt(index: usize) {
    let language = get_current_language_suffix();
    let text = LOCALIZED_PROMPTS
        .iter()
        .find(|(suffix, _)| *suffix == language)
        .map_or(LOCALIZED_PROMPTS[1].1, |(_, texts)| *texts)[index];
    if let Some(handle) = PROMPT.load_full().filter(|h| h.is_open()) {
        if poll_due(&PROMPT_LAST_CHECK_MS)
            && let Some(next_stamp) = ui_layout_stamp(LAYOUT_FILE)
            && PROMPT_STAMP.load().as_deref().copied() != Some(next_stamp)
        {
            PROMPT_STAMP.store(Some(Arc::new(next_stamp)));
            if let Some((layout, _)) = load_ui_layout(LAYOUT_FILE) {
                if let Some(old) = PROMPT.swap(None)
                    && old.is_open()
                {
                    old.close();
                }
                let widget = PromptHud {
                    layout,
                    text: text.to_owned(),
                    close_requested: false,
                    closing: false,
                };
                PROMPT.store(host_services().ui.show(widget).map(Arc::new));
                return;
            }
        }
        let next = text.to_owned();
        let _ = handle.update(move |prompt| {
            prompt.text = next;
            prompt.close_requested = false;
        });
        return;
    }
    let Some((layout, stamp)) = load_ui_layout(LAYOUT_FILE) else {
        return;
    };
    let widget = PromptHud {
        layout,
        text: text.to_owned(),
        close_requested: false,
        closing: false,
    };
    PROMPT_STAMP.store(stamp.map(Arc::new));
    PROMPT.store(host_services().ui.show(widget).map(Arc::new));
}

struct PromptHud {
    layout: Vec<u8>,
    text: String,
    close_requested: bool,
    closing: bool,
}

impl Widget for PromptHud {
    fn name(&self) -> &str {
        WIDGET_NAME
    }

    fn layout(&self) -> Vec<u8> {
        self.layout.clone()
    }

    fn z_order(&self) -> i32 {
        Z_ORDER
    }

    fn render_bucket(&self) -> u32 {
        RENDER_BUCKET
    }

    fn render_groups(&self) -> UIGroupMask {
        UIGroupMask::every()
    }

    fn load(&mut self, ui: &mut UiMut<'_>) -> bool {
        set_layer_text(ui, PROMPT_LAYER_ID, &self.text);
        ui.play_animation_from_start(OPEN_ANIM);
        true
    }

    fn tick(&mut self, ui: &mut UiMut<'_>) -> Tick {
        if self.closing {
            if !self.close_requested {
                self.closing = false;
                set_layer_text(ui, PROMPT_LAYER_ID, &self.text);
                ui.play_animation_from_start(OPEN_ANIM);
                return Tick::Keep;
            }
            return if ui.is_animation_done(CLOSE_ANIM) {
                Tick::Close
            } else {
                Tick::Keep
            };
        }
        if self.close_requested {
            self.closing = true;
            ui.play_animation_from_start(CLOSE_ANIM);
            return Tick::Keep;
        }
        set_layer_text(ui, PROMPT_LAYER_ID, &self.text);
        Tick::Keep
    }
}

fn set_layer_text(ui: &mut UiMut<'_>, layer_id: u32, text: &str) {
    let Some(mut part) = ui.part_by_layer_id_mut(layer_id) else {
        return;
    };
    if part.as_ref().text().as_deref() != Some(text) {
        part.set_text(text);
    }
}
