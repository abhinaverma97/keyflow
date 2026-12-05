use std::time::{SystemTime, UNIX_EPOCH};

const STORIES_RAW: &str = include_str!("story.txt");

struct Rng {
    state: u64,
}

impl Rng {
    fn from_time() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            state: nanos ^ 0xA076_1D64_78BD_642F,
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        if x == 0 {
            x = 0x9E37_79B9_7F4A_7C15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % upper
    }
}

/// Streams atmospheric, flow-tuned stories in a fresh shuffled order on every launch
/// so restarting Keyflow always starts with a different story.
pub struct StoryStream {
    stories: Vec<Vec<&'static str>>,
    order: Vec<usize>,
    order_pos: usize,
    word_pos: usize,
    rng: Rng,
}

impl StoryStream {
    pub fn new() -> Self {
        let stories: Vec<Vec<&'static str>> = STORIES_RAW
            .split("===")
            .map(|s| s.split_whitespace().collect::<Vec<&'static str>>())
            .filter(|w| !w.is_empty())
            .collect();

        let count = stories.len().max(1);
        let order: Vec<usize> = (0..count).collect();
        let mut stream = Self {
            stories,
            order,
            order_pos: 0,
            word_pos: 0,
            rng: Rng::from_time(),
        };
        stream.shuffle_order(None);
        stream
    }

    fn shuffle_order(&mut self, avoid_first: Option<usize>) {
        let n = self.order.len();
        for i in (1..n).rev() {
            let j = self.rng.gen_range(i + 1);
            self.order.swap(i, j);
        }
        if let Some(prev) = avoid_first {
            if n > 1 && self.order[0] == prev {
                self.order.swap(0, 1);
            }
        }
        self.order_pos = 0;
        self.word_pos = 0;
    }

    /// Pick a fresh, different story immediately (for Ctrl+L / New Story).
    pub fn pick_new_story(&mut self) {
        let current = self.order.get(self.order_pos).copied();
        self.shuffle_order(current);
    }

    pub fn next_chunk(&mut self, count: usize) -> String {
        if self.stories.is_empty() {
            return String::from("soft rain falls across quiet glass");
        }
        let mut out = String::with_capacity(count * 6);
        for i in 0..count {
            if i > 0 {
                out.push(' ');
            }
            let story_idx = self.order[self.order_pos];
            let words = &self.stories[story_idx];
            out.push_str(words[self.word_pos]);
            self.word_pos += 1;
            if self.word_pos >= words.len() {
                self.word_pos = 0;
                self.order_pos += 1;
                if self.order_pos >= self.order.len() {
                    self.shuffle_order(Some(story_idx));
                }
            }
        }
        out
    }
}
