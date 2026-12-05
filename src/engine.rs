use std::collections::VecDeque;
use std::time::Instant;

use crate::generator::StoryStream;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharStatus {
    Pending,
    Typed,
    Error,
}

#[derive(Debug, Clone)]
pub struct CharItem {
    pub ch: char,
    pub status: CharStatus,
    pub pop_t: f32,
}

pub struct TypingEngine {
    pub chars: Vec<CharItem>,
    pub cursor: usize,
    story: StoryStream,

    // Smooth visual animation state
    pub scroll_x: f32,
    pub target_scroll_x: f32,
    pub caret_x: f32,
    pub target_caret_x: f32,
    pub shake_offset: f32,
    pub shake_vel: f32,

    /// Rolling flow intensity (0.0..=1.0) based on typing cadence
    pub flow_energy: f32,
    pub idle_time: f32,
    pub caret_pulse: f32,

    /// Rolling timestamps of correct keystrokes for live WPM
    key_times: VecDeque<Instant>,
    pub display_wpm: f32,

    /// Set true whenever text string changed and DirectWrite layout must be rebuilt
    pub text_dirty: bool,
}

impl TypingEngine {
    pub fn new() -> Self {
        let story = StoryStream::new();
        let mut engine = Self {
            chars: Vec::with_capacity(320),
            cursor: 0,
            story,
            scroll_x: 0.0,
            target_scroll_x: 0.0,
            caret_x: 0.0,
            target_caret_x: 0.0,
            shake_offset: 0.0,
            shake_vel: 0.0,
            flow_energy: 0.0,
            idle_time: 0.0,
            caret_pulse: 0.0,
            key_times: VecDeque::with_capacity(128),
            display_wpm: 0.0,
            text_dirty: true,
        };
        engine.ensure_ahead();
        engine
    }

    pub fn restart_story(&mut self) {
        self.chars.clear();
        self.cursor = 0;
        self.story.pick_new_story();
        self.scroll_x = 0.0;
        self.target_scroll_x = 0.0;
        self.caret_x = 0.0;
        self.target_caret_x = 0.0;
        self.shake_offset = 0.0;
        self.shake_vel = 0.0;
        self.flow_energy = 0.0;
        self.idle_time = 0.0;
        self.key_times.clear();
        self.display_wpm = 0.0;
        self.ensure_ahead();
        self.text_dirty = true;
    }

    pub fn text_string(&self) -> String {
        self.chars.iter().map(|c| c.ch).collect()
    }

    pub fn current_target_char(&self) -> Option<char> {
        self.chars.get(self.cursor).map(|c| c.ch)
    }

    /// Ensure there are always plenty of upcoming story characters ahead of cursor.
    fn ensure_ahead(&mut self) {
        let mut appended = false;
        while self.chars.len().saturating_sub(self.cursor) < 160 {
            if !self.chars.is_empty() {
                self.chars.push(CharItem {
                    ch: ' ',
                    status: CharStatus::Pending,
                    pop_t: 1.0,
                });
            }
            let seg = self.story.next_chunk(10);
            for ch in seg.chars() {
                self.chars.push(CharItem {
                    ch,
                    status: CharStatus::Pending,
                    pop_t: 1.0,
                });
            }
            appended = true;
        }
        if appended {
            self.text_dirty = true;
        }
    }

    /// Trim characters far to the left of the cursor so memory and layout stay fast.
    pub fn trim_history_if_needed(&mut self, max_history: usize) -> usize {
        if self.cursor > max_history {
            let remove_count = self.cursor - (max_history / 2);
            self.chars.drain(0..remove_count);
            self.cursor -= remove_count;
            self.text_dirty = true;
            return remove_count;
        }
        0
    }

    pub fn on_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        self.idle_time = 0.0;

        if self.cursor >= self.chars.len() {
            self.ensure_ahead();
        }
        if let Some(target) = self.chars.get_mut(self.cursor) {
            if target.ch == ch {
                target.status = CharStatus::Typed;
                target.pop_t = 0.0;
                self.cursor += 1;
                self.flow_energy = (self.flow_energy + 0.14).min(1.0);
                self.key_times.push_back(Instant::now());
                self.ensure_ahead();
            } else {
                // Flash coral and hold until the right letter is typed
                target.status = CharStatus::Error;
                target.pop_t = 0.0;
                self.shake_vel = 140.0;
                self.flow_energy = (self.flow_energy - 0.12).max(0.0);
            }
        }
    }

    pub fn on_backspace(&mut self) {
        self.idle_time = 0.0;
        if let Some(curr) = self.chars.get_mut(self.cursor) {
            if curr.status == CharStatus::Error {
                curr.status = CharStatus::Pending;
                return;
            }
        }
        if self.cursor > 0 {
            self.cursor -= 1;
            if let Some(prev) = self.chars.get_mut(self.cursor) {
                prev.status = CharStatus::Pending;
            }
        }
    }

    pub fn on_ctrl_backspace(&mut self) {
        self.idle_time = 0.0;
        if self.cursor == 0 {
            return;
        }
        while self.cursor > 0 && self.chars[self.cursor - 1].ch == ' ' {
            self.cursor -= 1;
            self.chars[self.cursor].status = CharStatus::Pending;
        }
        while self.cursor > 0 && self.chars[self.cursor - 1].ch != ' ' {
            self.cursor -= 1;
            self.chars[self.cursor].status = CharStatus::Pending;
        }
    }

    /// Advances smooth damping, character pop-in, caret pulse, and live WPM.
    pub fn tick(&mut self, dt: f32) -> bool {
        let dt = dt.clamp(0.001, 0.05);
        self.idle_time += dt;
        self.caret_pulse += dt * 3.2;

        let scroll_k = 1.0 - (-14.0 * dt).exp();
        let caret_k = 1.0 - (-22.0 * dt).exp();
        self.scroll_x += (self.target_scroll_x - self.scroll_x) * scroll_k;
        self.caret_x += (self.target_caret_x - self.caret_x) * caret_k;

        let spring_force = -280.0 * self.shake_offset - 24.0 * self.shake_vel;
        self.shake_vel += spring_force * dt;
        self.shake_offset += self.shake_vel * dt;
        if self.shake_offset.abs() < 0.05 && self.shake_vel.abs() < 0.5 {
            self.shake_offset = 0.0;
            self.shake_vel = 0.0;
        }

        if self.idle_time > 0.6 {
            self.flow_energy = (self.flow_energy - dt * 0.25).max(0.0);
        }

        let now = Instant::now();
        while let Some(&front) = self.key_times.front() {
            if now.duration_since(front).as_secs_f32() > 6.0 {
                self.key_times.pop_front();
            } else {
                break;
            }
        }
        let target_wpm = if self.idle_time > 2.5 || self.key_times.len() < 2 {
            if self.idle_time > 2.5 {
                self.key_times.clear();
            }
            0.0
        } else if let Some(&first) = self.key_times.front() {
            let span = now.duration_since(first).as_secs_f32().max(0.75);
            ((self.key_times.len() as f32) / 5.0) / (span / 60.0)
        } else {
            0.0
        };
        let wpm_k = 1.0 - (-8.0 * dt).exp();
        self.display_wpm += (target_wpm - self.display_wpm) * wpm_k;
        if self.display_wpm < 0.4 && target_wpm == 0.0 {
            self.display_wpm = 0.0;
        }

        let mut any_anim = (self.target_scroll_x - self.scroll_x).abs() > 0.2
            || (self.target_caret_x - self.caret_x).abs() > 0.2
            || self.shake_offset.abs() > 0.05
            || self.flow_energy > 0.01;

        for item in &mut self.chars {
            if item.pop_t < 1.0 {
                item.pop_t = (item.pop_t + dt * 7.5).min(1.0);
                any_anim = true;
            }
        }

        any_anim
    }
}
