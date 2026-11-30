//! One typing test: keys in, outcomes out.

use super::stats::{self, KeyRec, Summary};
use super::target::{MAX_EXTRA, Sep, Target};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    DeleteWord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Difficulty {
    #[default]
    Normal,
    /// Submitting a wrong word fails the test.
    Expert,
    /// Any wrong key fails the test.
    Master,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StopOnError {
    #[default]
    Off,
    Letter,
    Word,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Confidence {
    #[default]
    Off,
    /// Cannot go back to a previous word.
    On,
    /// Cannot delete at all.
    Max,
}

/// Every setting that changes how a key is handled.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rules {
    pub difficulty: Difficulty,
    pub stop_on_error: StopOnError,
    pub confidence: Confidence,
    /// Allow going back into words that were typed correctly.
    pub freedom: bool,
    /// A space always counts as input, even at the start of a word.
    pub strict_space: bool,
    /// Finish as soon as the last word is full, even if it has errors.
    pub quick_end: bool,
    /// Accept a base letter in place of its accented form.
    pub lazy: bool,
    /// Fail below these; 0 is off.
    pub min_wpm: u32,
    pub min_accuracy: u32,
    pub min_burst: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    WrongWord,
    WrongKey,
    MinSpeed,
    MinAccuracy,
    MinBurst,
    /// The game was lost.
    Traced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed.
    Ignored,
    Correct,
    Wrong,
    /// Wrong, and the key was not inserted.
    Blocked,
    /// A word was submitted.
    Word {
        correct: bool,
    },
    Deleted,
    Finished,
    Failed(Fail),
}

/// Minimums are not enforced before this.
const GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Default)]
pub struct WordState {
    pub typed: u16,
    pub done: bool,
    /// Submitted exactly right.
    pub correct: bool,
    /// Had at least one wrong key, even if fixed later.
    pub missed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Running,
    Done(Duration),
}

pub struct Session {
    pub target: Target,
    pub rules: Rules,
    words: Vec<WordState>,
    typed: Vec<char>,
    cur: usize,
    /// More words will be appended, so the last word is not the end.
    pub endless: bool,
    started: Option<Instant>,
    end: End,
    pub failed: Option<Fail>,
    keys: Vec<KeyRec>,
    presses: u32,
    hits: u32,
    /// First key of the current word.
    word_began: Option<Instant>,
    /// Speed of the last word submitted.
    burst: f64,
    /// Typing writes the target instead of following it.
    zen: bool,
    /// Wrong letters in a row that only differ by case.
    case_slips: u8,
}

impl Session {
    pub fn new(target: Target, rules: Rules, endless: bool) -> Self {
        let mut s = Self {
            words: Vec::new(),
            typed: Vec::new(),
            cur: 0,
            endless,
            started: None,
            end: End::Running,
            failed: None,
            keys: Vec::with_capacity(8192.max(target.chars.len() * 2)),
            presses: 0,
            hits: 0,
            word_began: None,
            burst: 0.0,
            zen: false,
            case_slips: 0,
            rules,
            target,
        };
        s.sync();
        s.fill_indent();
        s
    }

    /// Free typing: whatever is typed is right.
    pub fn zen() -> Self {
        let mut target = Target::new();
        target.push_open();
        Self { zen: true, ..Self::new(target, Rules::default(), true) }
    }

    pub fn is_zen(&self) -> bool {
        self.zen
    }

    /// Speed of the last word submitted.
    pub fn burst(&self) -> f64 {
        self.burst
    }

    /// Recent mistakes all look like caps lock.
    pub fn caps_suspected(&self) -> bool {
        self.case_slips >= 3
    }

    /// A minimum that is not being met. Nothing is judged in the first seconds.
    pub fn below_minimum(&self, now: Instant) -> Option<Fail> {
        if !self.is_running() || self.elapsed(now) < GRACE {
            return None;
        }
        let r = &self.rules;
        if r.min_accuracy > 0 && self.accuracy() < r.min_accuracy as f64 {
            return Some(Fail::MinAccuracy);
        }
        if r.min_wpm > 0 && self.wpm(now) < r.min_wpm as f64 {
            return Some(Fail::MinSpeed);
        }
        None
    }

    /// Grow the buffers to match the target. Call after appending words.
    fn sync(&mut self) {
        self.words.resize(self.target.len(), WordState::default());
        self.typed.resize(self.target.slots(), '\0');
    }

    /// Append words. Allocates, so modes do this in batches.
    pub fn extend(&mut self, f: impl FnOnce(&mut Target)) {
        f(&mut self.target);
        self.sync();
        self.keys.reserve(1024);
        if self.words.get(self.cur).is_some_and(|w| w.done) && self.cur + 1 < self.target.len() {
            self.cur += 1;
        }
        self.fill_indent();
    }

    pub fn current(&self) -> usize {
        self.cur
    }

    pub fn state(&self, i: usize) -> WordState {
        self.words[i]
    }

    pub fn typed(&self, i: usize) -> &[char] {
        let slot = self.target.words[i].slot as usize;
        &self.typed[slot..slot + self.words[i].typed as usize]
    }

    /// Characters typed past the end of word `i`.
    pub fn extra(&self, i: usize) -> usize {
        (self.words[i].typed as usize).saturating_sub(self.target.words[i].len as usize)
    }

    pub fn words_done(&self) -> usize {
        self.cur + usize::from(self.words.get(self.cur).is_some_and(|w| w.done))
    }

    pub fn is_running(&self) -> bool {
        self.started.is_some() && self.end == End::Running
    }

    pub fn has_started(&self) -> bool {
        self.started.is_some()
    }

    pub fn is_over(&self) -> bool {
        self.end != End::Running
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        match (self.end, self.started) {
            (End::Done(d), _) => d,
            (_, Some(s)) => now.saturating_duration_since(s),
            _ => Duration::ZERO,
        }
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.started
    }

    /// End the test. `at` is the moment it should be considered over.
    pub fn finish(&mut self, at: Instant) {
        if self.end == End::Running {
            self.end = End::Done(self.elapsed(at));
        }
    }

    pub fn fail(&mut self, why: Fail, at: Instant) -> Outcome {
        self.finish(at);
        self.failed = Some(why);
        Outcome::Failed(why)
    }

    pub fn matches(&self, want: char, got: char) -> bool {
        want == got || (self.rules.lazy && fold(want) == got)
    }

    /// Word `i` as typed so far equals its target.
    fn exact(&self, i: usize) -> bool {
        let (want, got) = (self.target.word(i), self.typed(i));
        want.len() == got.len() && want.iter().zip(got).all(|(w, g)| self.matches(*w, *g))
    }

    fn fill_indent(&mut self) {
        let Some(w) = self.target.words.get(self.cur).copied() else { return };
        let st = &mut self.words[self.cur];
        if st.typed < w.indent && !st.done {
            for k in 0..w.indent as usize {
                self.typed[w.slot as usize + k] = self.target.chars[w.start as usize + k];
            }
            st.typed = w.indent;
        }
    }

    fn record(&mut self, now: Instant, ok: bool, want: char) {
        self.presses += 1;
        self.hits += u32::from(ok);
        let at = self.elapsed(now);
        self.keys.push(KeyRec { at_ms: at.as_millis() as u32, ok, want });
        if !ok {
            self.words[self.cur].missed = true;
        }
    }

    pub fn on_key(&mut self, key: Key, now: Instant) -> Outcome {
        if self.is_over() || self.target.is_empty() || self.words[self.cur].done {
            return Outcome::Ignored;
        }
        if self.zen {
            return self.on_zen(key, now);
        }
        match key {
            Key::Char(' ') => self.on_space(now),
            Key::Enter => self.on_enter(now),
            Key::Char(c) if c.is_control() => Outcome::Ignored,
            Key::Char(c) => self.on_char(c, now),
            Key::Backspace => self.on_backspace(),
            Key::DeleteWord => self.on_delete_word(),
        }
    }

    fn start(&mut self, now: Instant) {
        self.started.get_or_insert(now);
        self.word_began.get_or_insert(now);
    }

    fn on_zen(&mut self, key: Key, now: Instant) -> Outcome {
        match key {
            Key::Char(' ') | Key::Enter => {
                if self.words[self.cur].typed == 0 {
                    return Outcome::Ignored;
                }
                if key == Key::Enter {
                    self.target.words[self.cur].sep = Sep::Newline;
                }
                self.record(now, true, ' ');
                self.target.push_open();
                self.sync();
                self.submit(now)
            }
            Key::Char(c) if c.is_control() => Outcome::Ignored,
            Key::Char(c) => {
                if !self.target.grow(c) {
                    return Outcome::Ignored;
                }
                self.start(now);
                self.typed.push(c);
                self.words[self.cur].typed += 1;
                self.record(now, true, c);
                Outcome::Correct
            }
            Key::Backspace if self.words[self.cur].typed > 0 => {
                self.target.shrink();
                self.typed.pop();
                self.words[self.cur].typed -= 1;
                Outcome::Deleted
            }
            Key::Backspace | Key::DeleteWord => {
                if self.words[self.cur].typed == 0 {
                    if !self.target.pop_open() {
                        return Outcome::Ignored;
                    }
                    self.words.pop();
                    self.cur -= 1;
                    let st = &mut self.words[self.cur];
                    st.done = false;
                    st.correct = false;
                    self.target.words[self.cur].sep = Sep::Space;
                }
                if key == Key::DeleteWord {
                    while self.words[self.cur].typed > 0 {
                        self.target.shrink();
                        self.typed.pop();
                        self.words[self.cur].typed -= 1;
                    }
                }
                Outcome::Deleted
            }
        }
    }

    fn on_char(&mut self, c: char, now: Instant) -> Outcome {
        let w = self.target.words[self.cur];
        let n = self.words[self.cur].typed as usize;
        if n >= w.len as usize + MAX_EXTRA {
            return Outcome::Ignored;
        }
        self.start(now);
        let want = (n < w.len as usize).then(|| self.target.chars[w.start as usize + n]);
        let ok = want.is_some_and(|x| self.matches(x, c));
        self.record(now, ok, want.unwrap_or(' '));
        match want {
            Some(x) if !ok && c.is_alphabetic() && swapped(x, c) => {
                self.case_slips = self.case_slips.saturating_add(1);
            }
            _ if c.is_alphabetic() => self.case_slips = 0,
            _ => {}
        }
        if !ok && self.rules.difficulty == Difficulty::Master {
            return self.fail(Fail::WrongKey, now);
        }
        if !ok && self.rules.stop_on_error == StopOnError::Letter {
            return Outcome::Blocked;
        }
        self.typed[w.slot as usize + n] = c;
        self.words[self.cur].typed += 1;

        let last = !self.endless && self.cur + 1 == self.target.len();
        if last && n + 1 >= w.len as usize && (self.rules.quick_end || self.exact(self.cur)) {
            return self.submit(now);
        }
        if ok { Outcome::Correct } else { Outcome::Wrong }
    }

    fn on_space(&mut self, now: Instant) -> Outcome {
        let w = self.target.words[self.cur];
        let n = self.words[self.cur].typed;
        // A literal space inside the word (manual indentation).
        if n < w.len && self.target.chars[(w.start + n as u32) as usize] == ' ' {
            return self.on_char(' ', now);
        }
        if n <= w.indent {
            // Nothing typed yet: a stray space is ignored, or is an error when strict.
            if !self.rules.strict_space {
                return Outcome::Ignored;
            }
            return self.on_char(' ', now);
        }
        if w.sep == Sep::Newline {
            return self.wrong_separator(now);
        }
        self.on_separator(now)
    }

    fn on_enter(&mut self, now: Instant) -> Outcome {
        let w = self.target.words[self.cur];
        if self.words[self.cur].typed <= w.indent {
            return Outcome::Ignored;
        }
        if w.sep == Sep::Space {
            return self.wrong_separator(now);
        }
        self.on_separator(now)
    }

    /// Space where Enter was due, or the reverse. Counted, never inserted.
    fn wrong_separator(&mut self, now: Instant) -> Outcome {
        self.start(now);
        let w = self.target.words[self.cur];
        let n = self.words[self.cur].typed;
        let want = match (n < w.len, w.sep) {
            (true, _) => self.target.chars[(w.start + n as u32) as usize],
            (_, Sep::Space) => ' ',
            (_, Sep::Newline) => '\n',
        };
        self.record(now, false, want);
        if self.rules.difficulty == Difficulty::Master {
            return self.fail(Fail::WrongKey, now);
        }
        Outcome::Blocked
    }

    fn on_separator(&mut self, now: Instant) -> Outcome {
        self.start(now);
        let correct = self.exact(self.cur);
        let w = self.target.words[self.cur];
        let n = self.words[self.cur].typed;
        let want = if n < w.len {
            self.target.chars[(w.start + n as u32) as usize]
        } else if w.sep == Sep::Newline {
            '\n'
        } else {
            ' '
        };
        // Submitting a word that still has errors is itself a wrong key.
        self.record(now, correct, want);
        if !correct {
            if self.rules.difficulty == Difficulty::Master {
                return self.fail(Fail::WrongKey, now);
            }
            if self.rules.stop_on_error != StopOnError::Off {
                return Outcome::Blocked;
            }
        }
        self.submit(now)
    }

    /// Start the clock now, and again as long as nothing has been typed.
    pub fn begin(&mut self, now: Instant) {
        if self.presses == 0 && !self.is_over() {
            self.started = Some(now);
        }
    }

    /// Move on from the current word as it is, without a key.
    pub fn advance(&mut self, now: Instant) {
        if !self.is_over() && self.words.get(self.cur).is_some_and(|w| !w.done) {
            if !self.exact(self.cur) {
                self.words[self.cur].missed = true;
            }
            self.submit(now);
        }
    }

    /// Word `i` as typed so far is right and complete.
    pub fn is_exact(&self, i: usize) -> bool {
        self.exact(i)
    }

    fn submit(&mut self, now: Instant) -> Outcome {
        let correct = self.exact(self.cur);
        let typed = self.words[self.cur].typed as u32 - self.target.words[self.cur].indent as u32;
        if let Some(t) = self.word_began.take() {
            // The first key starts the clock, so it is not part of the interval.
            let secs = now.saturating_duration_since(t);
            self.burst = stats::per_minute(typed, secs);
        }
        let st = &mut self.words[self.cur];
        st.done = true;
        st.correct = correct;
        let slow = self.rules.min_burst > 0
            && typed > 1
            && self.burst > 0.0
            && self.burst < self.rules.min_burst as f64;
        if slow {
            return self.fail(Fail::MinBurst, now);
        }
        if !correct && self.rules.difficulty == Difficulty::Expert {
            return self.fail(Fail::WrongWord, now);
        }
        if self.cur + 1 == self.target.len() {
            if !self.endless {
                self.finish(now);
                return Outcome::Finished;
            }
            // Out of words: the mode must append before the next key.
            return Outcome::Word { correct };
        }
        self.cur += 1;
        self.fill_indent();
        Outcome::Word { correct }
    }

    fn can_go_back(&self) -> bool {
        self.cur > 0
            && self.rules.confidence == Confidence::Off
            && (self.rules.freedom || !self.words[self.cur - 1].correct)
    }

    fn go_back(&mut self) {
        self.words[self.cur].typed = 0;
        self.cur -= 1;
        let st = &mut self.words[self.cur];
        st.done = false;
        st.correct = false;
    }

    fn on_backspace(&mut self) -> Outcome {
        if self.rules.confidence == Confidence::Max || self.started.is_none() {
            return Outcome::Ignored;
        }
        if self.words[self.cur].typed > self.target.words[self.cur].indent {
            self.words[self.cur].typed -= 1;
            return Outcome::Deleted;
        }
        if self.can_go_back() {
            self.go_back();
            return Outcome::Deleted;
        }
        Outcome::Ignored
    }

    fn on_delete_word(&mut self) -> Outcome {
        if self.rules.confidence == Confidence::Max || self.started.is_none() {
            return Outcome::Ignored;
        }
        let indent = self.target.words[self.cur].indent;
        if self.words[self.cur].typed <= indent {
            if !self.can_go_back() {
                return Outcome::Ignored;
            }
            self.go_back();
        }
        let indent = self.target.words[self.cur].indent;
        self.words[self.cur].typed = indent;
        Outcome::Deleted
    }

    /// Characters that count towards speed, and all characters on screen.
    fn counted(&self) -> (u32, u32) {
        let (mut good, mut all) = (0, 0);
        for i in 0..self.target.len().min(self.cur + 1) {
            let (st, w) = (self.words[i], self.target.words[i]);
            let typed = (st.typed - st.typed.min(w.indent)) as u32;
            // The final word of a fixed test ends without a separator.
            let sep = u32::from(st.done && i + 1 < self.target.len());
            all += typed + sep;
            if st.done {
                if st.correct {
                    good += typed + sep;
                }
            } else {
                let ok = self
                    .typed(i)
                    .iter()
                    .zip(self.target.word(i))
                    .all(|(g, t)| self.matches(*t, *g));
                if ok && typed > 0 && st.typed <= w.len {
                    good += typed;
                }
            }
        }
        (good, all)
    }

    /// Accuracy so far, 0 to 100.
    pub fn accuracy(&self) -> f64 {
        if self.presses == 0 {
            return 100.0;
        }
        self.hits as f64 * 100.0 / self.presses as f64
    }

    pub fn errors(&self) -> u32 {
        self.presses - self.hits
    }

    pub fn presses(&self) -> u32 {
        self.presses
    }

    pub fn wpm(&self, now: Instant) -> f64 {
        stats::per_minute(self.counted().0, self.elapsed(now))
    }

    pub fn summary(&self, now: Instant) -> Summary {
        let (good, all) = self.counted();
        let missed =
            (0..self.target.len().min(self.cur + 1)).filter(|&i| self.words[i].missed).collect();
        stats::summarize(stats::Input {
            elapsed: self.elapsed(now),
            good,
            all,
            accuracy: self.accuracy(),
            presses: self.presses,
            hits: self.hits,
            keys: &self.keys,
            missed_words: missed,
            failed: self.failed,
        })
    }
}

fn swapped(want: char, got: char) -> bool {
    want != got && want.to_lowercase().eq(got.to_lowercase())
}

/// Base letter of common Latin accented characters.
fn fold(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' => 'o',
        'ř' => 'r',
        'ș' | 'ş' | 'ś' | 'š' => 's',
        'ț' | 'ţ' | 'ť' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ű' | 'ů' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'Ă' | 'Â' | 'À' | 'Á' | 'Ä' => 'A',
        'É' | 'È' | 'Ê' => 'E',
        'Î' | 'Í' => 'I',
        'Ö' | 'Ó' => 'O',
        'Ș' | 'Ş' | 'Š' => 'S',
        'Ț' | 'Ţ' => 'T',
        'Ü' | 'Ú' => 'U',
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, rules: Rules, keys: &str) -> (Session, Outcome) {
        let mut s = Session::new(Target::prose(text), rules, false);
        let o = feed(&mut s, keys);
        (s, o)
    }

    /// `<` is backspace, `^` is delete-word, `|` is enter.
    fn feed(s: &mut Session, keys: &str) -> Outcome {
        let t0 = Instant::now();
        let mut o = Outcome::Ignored;
        for (i, c) in keys.chars().enumerate() {
            let key = match c {
                '<' => Key::Backspace,
                '^' => Key::DeleteWord,
                '|' => Key::Enter,
                c => Key::Char(c),
            };
            o = s.on_key(key, t0 + Duration::from_millis(100 * i as u64));
        }
        o
    }

    #[test]
    fn perfect_run_finishes_without_trailing_space() {
        let (s, o) = run("ab cd", Rules::default(), "ab cd");
        assert_eq!(o, Outcome::Finished);
        assert_eq!(s.accuracy(), 100.0);
        // 5 chars in 0.4 s: one standard word per 0.4 s = 150 wpm.
        assert!((s.wpm(Instant::now()) - 150.0).abs() < 1e-6);
    }

    #[test]
    fn wrong_words_do_not_count() {
        let (s, o) = run("ab cd", Rules::default(), "ax cd");
        assert_eq!(o, Outcome::Finished);
        let sum = s.summary(Instant::now());
        // Only "cd" counts: 2 chars / 5 / (0.4 s / 60) = 60.
        assert!((sum.wpm - 60.0).abs() < 1e-6);
        assert!((sum.raw - 150.0).abs() < 1e-6);
        assert_eq!(sum.missed_words, [0]);
        // a ok, x wrong, space on a wrong word is wrong, c ok, d ok.
        assert!((sum.accuracy - 60.0).abs() < 1e-6);
    }

    #[test]
    fn last_word_with_error_waits_unless_quick_end() {
        let (_, o) = run("ab", Rules::default(), "ax");
        assert_eq!(o, Outcome::Wrong);
        let (_, o) = run("ab", Rules::default(), "ax ");
        assert_eq!(o, Outcome::Finished);
        let (_, o) = run("ab", Rules { quick_end: true, ..Rules::default() }, "ax");
        assert_eq!(o, Outcome::Finished);
    }

    #[test]
    fn extras_are_capped() {
        let (s, o) = run("a b", Rules::default(), &"z".repeat(60));
        assert_eq!(o, Outcome::Ignored);
        assert_eq!(s.extra(0), MAX_EXTRA);
    }

    #[test]
    fn leading_space_obeys_strict_space() {
        let (s, o) = run("ab cd", Rules::default(), " ");
        assert_eq!(o, Outcome::Ignored);
        assert!(!s.has_started());
        let (s, o) = run("ab cd", Rules { strict_space: true, ..Rules::default() }, " ");
        assert_eq!(o, Outcome::Wrong);
        assert_eq!(s.current(), 0);
    }

    #[test]
    fn going_back() {
        // Wrong word: allowed.
        assert_eq!(run("ab cd", Rules::default(), "ax <").0.current(), 0);
        // Correct word: only with freedom.
        assert_eq!(run("ab cd", Rules::default(), "ab <").0.current(), 1);
        let free = Rules { freedom: true, ..Rules::default() };
        assert_eq!(run("ab cd", free, "ab <").0.current(), 0);
        // Confidence blocks it either way.
        for confidence in [Confidence::On, Confidence::Max] {
            let r = Rules { confidence, freedom: true, ..Rules::default() };
            assert_eq!(run("ab cd", r, "ax <").0.current(), 1);
        }
    }

    #[test]
    fn confidence_max_never_deletes() {
        let r = Rules { confidence: Confidence::Max, ..Rules::default() };
        for keys in ["ax<", "ax^"] {
            let (s, o) = run("ab cd", r, keys);
            assert_eq!(o, Outcome::Ignored);
            assert_eq!(s.typed(0).len(), 2);
        }
    }

    #[test]
    fn delete_word_clears_then_steps_back() {
        let (s, _) = run("abc def", Rules::default(), "abx de^");
        assert_eq!((s.current(), s.typed(1).len()), (1, 0));
        let (s, _) = run("abc def", Rules::default(), "abx de^^");
        assert_eq!((s.current(), s.typed(0).len()), (0, 0));
    }

    #[test]
    fn stop_on_error() {
        let letter = Rules { stop_on_error: StopOnError::Letter, ..Rules::default() };
        let (s, o) = run("ab cd", letter, "ax");
        assert_eq!((o, s.typed(0).len()), (Outcome::Blocked, 1));
        let word = Rules { stop_on_error: StopOnError::Word, ..Rules::default() };
        let (s, o) = run("ab cd", word, "ax ");
        assert_eq!((o, s.current()), (Outcome::Blocked, 0));
    }

    #[test]
    fn difficulty() {
        let expert = Rules { difficulty: Difficulty::Expert, ..Rules::default() };
        assert_eq!(run("ab cd", expert, "ax").1, Outcome::Wrong);
        assert_eq!(run("ab cd", expert, "ax ").1, Outcome::Failed(Fail::WrongWord));
        let master = Rules { difficulty: Difficulty::Master, ..Rules::default() };
        assert_eq!(run("ab cd", master, "ax").1, Outcome::Failed(Fail::WrongKey));
        let (mut s, _) = run("ab cd", master, "ax");
        assert_eq!(feed(&mut s, "b"), Outcome::Ignored);
    }

    /// Every rule combination: never panics, and the state stays consistent.
    #[test]
    fn all_rule_combinations_hold_invariants() {
        let mut rng = fastrand::Rng::with_seed(7);
        let mut combos = 0;
        for d in [Difficulty::Normal, Difficulty::Expert, Difficulty::Master] {
            for stop in [StopOnError::Off, StopOnError::Letter, StopOnError::Word] {
                for conf in [Confidence::Off, Confidence::On, Confidence::Max] {
                    for bits in 0..16u8 {
                        combos += 1;
                        let rules = Rules {
                            difficulty: d,
                            stop_on_error: stop,
                            confidence: conf,
                            freedom: bits & 1 != 0,
                            strict_space: bits & 2 != 0,
                            quick_end: bits & 4 != 0,
                            lazy: bits & 8 != 0,
                            ..Rules::default()
                        };
                        for target in [
                            Target::prose("ab cé de"),
                            Target::lines("if a:\n    b c\nd", true),
                            Target::lines("if a:\n    b c\nd", false),
                        ] {
                            let mut s = Session::new(target, rules, false);
                            let mut now = Instant::now();
                            for _ in 0..200 {
                                let key = match rng.u8(0..12) {
                                    0 => Key::Backspace,
                                    1 => Key::DeleteWord,
                                    2 => Key::Enter,
                                    3 | 4 => Key::Char(' '),
                                    _ => Key::Char(rng.choice(*b"abcde:if").unwrap() as char),
                                };
                                let over = s.is_over();
                                now += Duration::from_millis(5);
                                let o = s.on_key(key, now);
                                assert!(!over || o == Outcome::Ignored);
                                assert!(s.current() < s.target.len());
                                assert!((0.0..=100.0).contains(&s.accuracy()));
                                for i in 0..s.target.len() {
                                    assert!(s.extra(i) <= MAX_EXTRA);
                                    assert!(i <= s.current() || s.state(i).typed == 0);
                                }
                                assert_eq!(
                                    s.failed.is_some(),
                                    matches!(o, Outcome::Failed(_)) || (over && s.failed.is_some())
                                );
                            }
                            let sum = s.summary(now);
                            assert!(sum.wpm <= sum.raw + 1e-9);
                        }
                    }
                }
            }
        }
        assert_eq!(combos, 432);
    }

    #[test]
    fn lazy_accepts_base_letters() {
        assert_eq!(run("né", Rules::default(), "ne").1, Outcome::Wrong);
        let lazy = Rules { lazy: true, ..Rules::default() };
        assert_eq!(run("né", lazy, "ne").1, Outcome::Finished);
    }

    #[test]
    fn code_needs_enter_and_fills_indent() {
        let mut s = Session::new(Target::lines("a:\n    b", true), Rules::default(), false);
        assert_eq!(feed(&mut s, "a: "), Outcome::Blocked);
        assert_eq!(feed(&mut s, "|"), Outcome::Word { correct: true });
        assert_eq!(s.typed(1), [' ', ' ', ' ', ' ']);
        assert_eq!(feed(&mut s, "b"), Outcome::Finished);
        // Filled indent earns nothing: "a:" + newline + "b".
        assert_eq!(s.summary(Instant::now()).chars, 4);
    }

    #[test]
    fn manual_indent_types_spaces() {
        let mut s = Session::new(Target::lines("a\n  b", false), Rules::default(), false);
        assert_eq!(feed(&mut s, "a|  b"), Outcome::Finished);
        assert_eq!(s.accuracy(), 100.0);
    }

    #[test]
    fn endless_sessions_do_not_finish() {
        let mut s = Session::new(Target::prose("a b"), Rules::default(), true);
        feed(&mut s, "a ");
        s.extend(|t| t.push("c", 0, Sep::Space));
        assert_eq!(feed(&mut s, "b c "), Outcome::Word { correct: true });
        assert!(!s.is_over());
        // Out of words: keys wait until more arrive.
        assert_eq!(feed(&mut s, "x"), Outcome::Ignored);
        s.extend(|t| t.push("d", 0, Sep::Space));
        assert_eq!(feed(&mut s, "d"), Outcome::Correct);
    }

    #[test]
    fn zen_writes_its_own_text() {
        let mut s = Session::zen();
        feed(&mut s, "hey you");
        assert_eq!((s.current(), s.target.len()), (1, 2));
        assert_eq!(s.typed(1), ['y', 'o', 'u']);
        feed(&mut s, "<<<<");
        assert_eq!(s.current(), 0);
        feed(&mut s, "a^b|c");
        assert_eq!(s.target.words[0].sep, Sep::Newline);
        assert_eq!(s.target.chars, ['b', 'c']);
        assert_eq!(s.typed(1), ['c']);
        assert_eq!(s.accuracy(), 100.0);
        // Random editing never panics and stays in step.
        let mut rng = fastrand::Rng::with_seed(2);
        for _ in 0..3000 {
            let k = *b"ab <^|<".get(rng.usize(0..7)).unwrap() as char;
            feed(&mut s, &k.to_string());
            assert_eq!(s.current() + 1, s.target.len());
            assert_eq!(s.typed(s.current()), s.target.word(s.current()));
        }
    }

    #[test]
    fn minimums() {
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        let rules = Rules { min_wpm: 50, min_accuracy: 80, ..Rules::default() };
        let mut s = Session::new(Target::prose("abcd efgh"), rules, false);
        s.on_key(Key::Char('a'), at(0));
        assert_eq!(s.below_minimum(at(2900)), None);
        assert_eq!(s.below_minimum(at(3100)), Some(Fail::MinSpeed));
        s.on_key(Key::Char('x'), at(3200));
        assert_eq!(s.below_minimum(at(3300)), Some(Fail::MinAccuracy));
        let rules = Rules { min_burst: 60, ..Rules::default() };
        let mut s = Session::new(Target::prose("abcd efgh"), rules, false);
        for (i, c) in "abcd".chars().enumerate() {
            s.on_key(Key::Char(c), at(i as u64 * 1000));
        }
        assert_eq!(s.on_key(Key::Char(' '), at(4000)), Outcome::Failed(Fail::MinBurst));
    }

    #[test]
    fn caps_lock_is_noticed() {
        let (s, _) = run("abc def", Rules::default(), "ABC");
        assert!(s.caps_suspected());
        let (s, _) = run("abc def", Rules::default(), "ABc");
        assert!(!s.caps_suspected());
    }
}
