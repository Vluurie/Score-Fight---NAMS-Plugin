//! Main Score Fight HUD widget (timer, style rank, score, top-3 board, end banner).

use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use nams_sdk::arc_swap::ArcSwapOption;
use nams_sdk::services::host_services;
use nams_sdk::ui::text::NumericString;
use nams_sdk::ui::{Handle, Tick, UiMut, Widget};

use crate::get_plugin_state;
use crate::score_fight::{RANK_MULTIPLIERS, ScoreFightState, TOP_RANK};

pub(crate) mod layout;

pub(crate) use layout::{LayoutStamp, load_ui_layout, poll_due, ui_layout_stamp};

const NAME: &str = "score_fight_hud";
const LAYOUT_FILE: &str = "score_fight.uid.xml";
const Z_ORDER: i32 = 100;
const RENDER_BUCKET: u32 = 66;

const ENTER: i32 = 0;
const EXIT: i32 = 1;
const KICK: i32 = 2;
const RANK_UP: i32 = 3;
const RANK_DOWN: i32 = 4;
const GAUGE: i32 = 5;
const TOP_PULSE: i32 = 6;
const BANNER_IN: i32 = 7;
const NEW_RECORD: i32 = 8;
const BANNER_OUT: i32 = 9;
const GAUGE_START: f32 = 5.0;
const GAUGE_STEP: f32 = 0.002;

const TIMER_VALUE: u32 = 5;
const RANK_GROUPS: [u32; 7] = [15, 18, 21, 24, 27, 30, 33];
const MULTIPLIER: u32 = 36;
const SCORE_VALUE: u32 = 42;
const BOARD_RANKS: [u32; 3] = [47, 49, 51];
const BOARD_SCORES: [u32; 3] = [48, 50, 52];
const BANNER: u32 = 53;
const BANNER_GAME_OVER: u32 = 58;
const BANNER_TIME_UP: u32 = 59;
const BANNER_SCORE: u32 = 60;
const BANNER_RECORD: u32 = 61;

const BOARD_LABELS: [&str; 3] = ["1", "2", "3"];

static HUD: ArcSwapOption<Handle<ScoreFightHud>> = ArcSwapOption::const_empty();
static HUD_STAMP: ArcSwapOption<LayoutStamp> = ArcSwapOption::const_empty();
static HUD_LAST_CHECK_MS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn show_hud() -> bool {
    if HUD.load().as_deref().is_some_and(Handle::is_open) {
        return false;
    }
    let Some((layout, stamp)) = load_ui_layout(LAYOUT_FILE) else {
        return false;
    };
    let shown = host_services().ui.show(ScoreFightHud::new(layout));
    HUD_STAMP.store(stamp.map(Arc::new));
    HUD.store(shown.map(Arc::new));
    shown.is_some()
}

pub(crate) fn reload_hud_if_changed() {
    if !HUD.load().as_deref().is_some_and(Handle::is_open) || !poll_due(&HUD_LAST_CHECK_MS) {
        return;
    }
    let Some(next_stamp) = ui_layout_stamp(LAYOUT_FILE) else {
        return;
    };
    if HUD_STAMP.load().as_deref().copied() == Some(next_stamp) {
        return;
    }
    HUD_STAMP.store(Some(Arc::new(next_stamp)));
    let Some((layout, _)) = load_ui_layout(LAYOUT_FILE) else {
        return;
    };
    if let Some(old) = HUD.swap(None)
        && old.is_open()
    {
        old.close();
    }
    let shown = host_services().ui.show(ScoreFightHud::new(layout));
    HUD.store(shown.map(Arc::new));
}

pub(crate) fn close_hud() {
    HUD_STAMP.store(None);
    if let Some(handle) = HUD.swap(None)
        && handle.is_open()
    {
        handle.close();
    }
}

fn show(ui: &mut UiMut<'_>, part: u32, visible: bool) {
    if let Some(mut part) = ui.part_mut(part) {
        part.set_visible(visible);
    }
}

fn write(ui: &mut UiMut<'_>, part: u32, text: &str) {
    if let Some(mut part) = ui.part_mut(part) {
        part.render_numeric_string(&NumericString::new(text));
    }
}

pub(crate) struct ScoreFightHud {
    layout: Vec<u8>,
    rank: usize,
    score: Option<i32>,
    gauge: Option<f32>,
    timer: String,
    board: Option<[i32; 3]>,
    ended: bool,
    closing: bool,
    pulsing: bool,
    leaving: bool,
}

impl ScoreFightHud {
    fn new(layout: Vec<u8>) -> Self {
        Self {
            layout,
            rank: 0,
            score: None,
            gauge: None,
            timer: String::new(),
            board: None,
            ended: false,
            closing: false,
            pulsing: false,
            leaving: false,
        }
    }

    fn leave(&mut self, ui: &mut UiMut<'_>) -> Tick {
        if !self.leaving {
            self.leaving = true;
            ui.play_animation_from_start(EXIT);
            return Tick::Keep;
        }
        if ui.is_animation_done(EXIT) {
            Tick::Close
        } else {
            Tick::Keep
        }
    }

    fn numbers(&mut self, ui: &mut UiMut<'_>, state: &ScoreFightState) {
        if self.score != Some(state.score) {
            if self.score.is_some_and(|shown| state.score > shown) {
                ui.play_animation_from_start(KICK);
            }
            write(ui, SCORE_VALUE, &state.score.to_string());
            self.score = Some(state.score);
        }
        let hundredths = (state.timer.max(0.0) * 100.0) as u32;
        let timer = format!(
            "{:02}:{:02}.{:02}",
            hundredths / 6000,
            hundredths / 100 % 60,
            hundredths % 100
        );
        if timer != self.timer {
            write(ui, TIMER_VALUE, &timer);
            self.timer = timer;
        }
        if self.board != Some(state.high_scores) {
            for (part, score) in BOARD_SCORES.into_iter().zip(state.high_scores) {
                write(ui, part, &score.to_string());
            }
            self.board = Some(state.high_scores);
        }
    }

    fn set_rank(&mut self, ui: &mut UiMut<'_>, rank: usize) {
        for group in RANK_GROUPS {
            show(ui, group, false);
        }
        if let Some(group) = RANK_GROUPS.get(rank) {
            show(ui, *group, true);
        }
        let mult = RANK_MULTIPLIERS.get(rank).copied().unwrap_or(1.0);
        write(ui, MULTIPLIER, &format!("x{mult:.2}"));
        self.rank = rank;
        self.pulsing = false;
    }

    fn rank(&mut self, ui: &mut UiMut<'_>, rank: usize) {
        if rank != self.rank {
            let animation = if rank > self.rank { RANK_UP } else { RANK_DOWN };
            self.set_rank(ui, rank);
            ui.play_animation_from_start(animation);
            return;
        }
        if rank == TOP_RANK && !self.pulsing && ui.is_animation_done(RANK_UP) {
            ui.play_animation_looped(TOP_PULSE);
            self.pulsing = true;
        }
    }

    fn gauge(&mut self, ui: &mut UiMut<'_>, style: f32) {
        let style = style.clamp(0.0, 1.0);
        if self
            .gauge
            .is_some_and(|shown| (shown - style).abs() < GAUGE_STEP)
        {
            return;
        }
        ui.play_animation_paused(GAUGE, GAUGE_START + style);
        self.gauge = Some(style);
    }

    fn banner(&mut self, ui: &mut UiMut<'_>, state: &ScoreFightState) -> bool {
        if state.game_over && !self.ended {
            self.ended = true;
            self.closing = false;
            show(ui, BANNER, true);
            show(ui, BANNER_TIME_UP, !state.player_dead);
            show(ui, BANNER_GAME_OVER, state.player_dead);
            show(ui, BANNER_RECORD, state.new_record);
            write(ui, BANNER_SCORE, &state.score.to_string());
            ui.play_animation_from_start(BANNER_IN);
            if state.new_record {
                ui.play_animation_looped(NEW_RECORD);
            }
        }
        if self.closing && ui.is_animation_done(BANNER_OUT) {
            show(ui, BANNER, false);
            show(ui, BANNER_RECORD, false);
            self.ended = false;
            self.closing = false;
            self.set_rank(ui, state.rank);
        }
        if !state.game_over && self.ended && !self.closing {
            self.closing = true;
            ui.play_animation_from_start(BANNER_OUT);
        }
        self.ended
    }
}

impl Widget for ScoreFightHud {
    fn name(&self) -> &str {
        NAME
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

    fn load(&mut self, ui: &mut UiMut<'_>) -> bool {
        for (part, label) in BOARD_RANKS.into_iter().zip(BOARD_LABELS) {
            write(ui, part, label);
        }
        write(ui, MULTIPLIER, &format!("x{:.2}", RANK_MULTIPLIERS[0]));
        ui.play_animation_from_start(ENTER);
        true
    }

    fn tick(&mut self, ui: &mut UiMut<'_>) -> Tick {
        let state = get_plugin_state().state.load();
        if !state.in_arena {
            return self.leave(ui);
        }
        if self.leaving {
            self.leaving = false;
            ui.play_animation_from_start(ENTER);
        }
        self.numbers(ui, &state);
        if !self.banner(ui, &state) {
            self.rank(ui, state.rank);
            self.gauge(ui, state.style);
        }
        Tick::Keep
    }
}
