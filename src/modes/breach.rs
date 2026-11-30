//! Breach: work through a made-up network one command at a time, before the
//! trace reaches you.

use super::{Console, Ctx, Entry, Hud, Info, Mode, Scene, Start, rank};
use crate::config::Level;
use crate::content::missions::{self, Mission};
use crate::engine::session::{Confidence, StopOnError};
use crate::engine::{Fail, Outcome, Rules, Session, Summary, Target};
use fastrand::Rng;
use std::ops::Range;
use std::time::{Duration, Instant};

pub const INFO: Info = Info {
    id: "breach",
    help: "type your way through a network before you are traced",
    amounts: &["breach_level", "mission"],
    ranked: true,
    make: || Box::new(Breach::default()),
};

/// What a level asks of you.
struct Pace {
    steps: u8,
    /// Typing at this speed throughout, with no relief, just gets you traced.
    wpm: f64,
    /// Trace added by a wrong key, in percent.
    slip: f64,
}

fn pace(l: Level) -> Pace {
    match l {
        Level::Easy => Pace { steps: 1, wpm: 14.0, slip: 1.0 },
        Level::Normal => Pace { steps: 2, wpm: 22.0, slip: 1.5 },
        Level::Hard => Pace { steps: 3, wpm: 34.0, slip: 2.5 },
    }
}

/// Trace removed over a whole mission without mistakes. A command's share grows
/// with the streak it continues.
const RELIEF: f64 = 30.0;
const MAX_STREAK: u32 = 5;

#[derive(Default)]
struct Breach {
    mission: Option<Mission>,
    console: Console,
    step: usize,
    /// Words of each step in the target.
    words: Vec<Range<usize>>,
    /// Percent per second.
    rate: f64,
    slip: f64,
    wpm: f64,
    trace: f64,
    /// When `trace` was last brought up to date.
    at: Duration,
    streak: u32,
    best_streak: u32,
    clean: usize,
}

impl Breach {
    /// Bring the trace up to `now`. Ends the test when it is full.
    fn settle(&mut self, s: &mut Session, now: Instant) {
        if !s.is_running() {
            return;
        }
        let at = s.elapsed(now);
        self.trace += at.saturating_sub(self.at).as_secs_f64() * self.rate;
        self.at = at;
        self.check(s, now);
    }

    fn check(&mut self, s: &mut Session, now: Instant) {
        if self.trace >= 100.0 && s.is_running() {
            // The moment it was full, if that was a while ago.
            let over = Duration::from_secs_f64((self.trace - 100.0) / self.rate);
            let began = s.started_at().unwrap_or(now);
            s.fail(Fail::Traced, now.checked_sub(over).unwrap_or(now).max(began));
            self.trace = 100.0;
        }
    }

    fn trace_at(&self, s: &Session, now: Instant) -> f64 {
        let more = s.elapsed(now).saturating_sub(self.at).as_secs_f64() * self.rate;
        (self.trace + more).min(100.0)
    }

    fn show_step(&mut self) {
        let Some(m) = &self.mission else { return };
        let Some(step) = m.steps.get(self.step) else { return };
        let c = &mut self.console;
        c.prompt.clone_from(&step.prompt);
        c.goal.clone_from(&step.goal);
        c.stage.clone_from(&step.stage);
        c.words = self.words[self.step].clone();
    }

    fn step_done(&mut self, s: &mut Session, now: Instant) {
        let Some(m) = &self.mission else { return };
        let step = &m.steps[self.step];
        self.console.log.push(Entry::Command(step.prompt.clone(), step.cmd.clone()));
        self.console.log.extend(step.out.iter().cloned().map(Entry::Output));
        if self.words[self.step].clone().all(|i| !s.state(i).missed) {
            self.streak += 1;
            self.clean += 1;
            self.best_streak = self.best_streak.max(self.streak);
            let share = 0.5 + 0.1 * self.streak.min(MAX_STREAK) as f64;
            self.trace = (self.trace - RELIEF * share / m.steps.len() as f64).max(0.0);
        } else {
            self.streak = 0;
        }
        self.step += 1;
        if self.step == m.steps.len() {
            s.finish(now);
        } else {
            self.show_step();
        }
    }
}

impl Mode for Breach {
    fn start(&mut self, Ctx { cfg, rng, .. }: Ctx) -> Result<Start, String> {
        let p = pace(cfg.breach_level);
        let m = missions::build(&cfg.mission, p.steps, rng)?;
        let mut chars = 0;
        for step in &m.steps {
            let from = self.words.last().map_or(0, |r: &Range<usize>| r.end);
            self.words.push(from..from + step.cmd.split(' ').count());
            chars += step.cmd.len() + 1;
        }
        let text: Vec<&str> = m.steps.iter().map(|s| s.cmd.as_str()).collect();
        // Every command has to be right before Enter takes it, as in a real shell.
        let user = cfg.rules();
        let rules = Rules {
            stop_on_error: match user.stop_on_error {
                StopOnError::Letter => StopOnError::Letter,
                _ => StopOnError::Word,
            },
            confidence: Confidence::Off,
            freedom: false,
            min_wpm: 0,
            min_burst: 0,
            ..user
        };
        // Endless, so the last command needs its Enter too.
        let session = Session::new(Target::lines(&text.join("\n"), true), rules, true);
        (self.wpm, self.slip) = (p.wpm, p.slip);
        self.rate = 100.0 / (chars as f64 * 12.0 / p.wpm);
        self.console = Console {
            log: m.brief.iter().cloned().map(Entry::Brief).collect(),
            title: m.title.clone(),
            ..Console::default()
        };
        self.console.log.push(Entry::Output(String::new()));
        self.mission = Some(m);
        self.show_step();
        Ok(Start::new(session))
    }

    fn on_outcome(&mut self, o: Outcome, s: &mut Session, _rng: &mut Rng, now: Instant) {
        self.settle(s, now);
        if matches!(o, Outcome::Wrong | Outcome::Blocked) {
            self.trace += self.slip;
            self.check(s, now);
        }
        if s.is_running() && s.words_done() >= self.console.words.end {
            self.step_done(s, now);
        }
    }

    fn on_tick(&mut self, s: &mut Session, now: Instant) {
        self.settle(s, now);
    }

    /// When the trace shows its next percent.
    fn wake(&self, s: &Session, now: Instant) -> Option<Duration> {
        let trace = self.trace_at(s, now);
        Some(Duration::from_secs_f64((trace.floor() + 1.0 - trace) / self.rate))
    }

    fn scene(&self, s: &Session, now: Instant) -> Scene<'_> {
        match self.mission {
            Some(_) => Scene::Console(&self.console, self.trace_at(s, now)),
            None => Scene::Text,
        }
    }

    fn verdict(&self, s: &Summary, seed: u64) -> Vec<(&'static str, String)> {
        let Some(m) = &self.mission else { return Vec::new() };
        let rank = match s.failed {
            Some(_) => "none".into(),
            None => {
                let score = score(s.wpm / (self.wpm * 2.5), s.accuracy, self.trace);
                rank(score, RANKS).to_string()
            }
        };
        let mut v = vec![
            ("mission", m.title.clone()),
            ("rank", rank),
            ("trace", format!("{:.0}%", self.trace)),
            ("commands", format!("{}/{}, {} clean", self.step, m.steps.len(), self.clean)),
            ("streak", self.best_streak.to_string()),
            ("seed", seed.to_string()),
        ];
        if s.failed.is_none() {
            v.push(("", m.done.clone()));
        }
        v
    }

    fn hud(&self, _s: &Session, _now: Instant) -> Hud {
        let n = self.mission.as_ref().map_or(1, |m| m.steps.len());
        Hud::of(self.step, n)
    }
}

/// `speed` is 1 at the speed the level is meant for.
fn score(speed: f64, accuracy: f64, trace: f64) -> f64 {
    40.0 * (1.0 - trace / 100.0)
        + 30.0 * ((accuracy - 85.0) / 15.0).clamp(0.0, 1.0)
        + 30.0 * speed.clamp(0.0, 1.0)
}

const RANKS: [f64; 4] = [90.0, 75.0, 60.0, 45.0];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::content::web::Pool;
    use crate::engine::Key;

    fn begin(set: &[(&str, &str)]) -> (Breach, Session) {
        let mut cfg = Config::default();
        for (k, v) in set {
            cfg.set(k, v).unwrap();
        }
        let mut b = Breach::default();
        let (mut rng, mut web) = (Rng::with_seed(5), Pool::default());
        let ctx = Ctx { cfg: &cfg, rng: &mut rng, text: None, seed: 5, web: &mut web };
        let s = b.start(ctx).unwrap().session;
        (b, s)
    }

    fn press(b: &mut Breach, s: &mut Session, k: Key, now: Instant) -> Outcome {
        let o = s.on_key(k, now);
        b.on_outcome(o, s, &mut Rng::with_seed(0), now);
        o
    }

    /// Type every command without mistakes.
    fn play(b: &mut Breach, s: &mut Session, t0: Instant, gap: Duration) -> Instant {
        let text: String =
            b.mission.as_ref().unwrap().steps.iter().map(|s| s.cmd.clone() + "\n").collect();
        let mut now = t0;
        for c in text.chars() {
            press(b, s, if c == '\n' { Key::Enter } else { Key::Char(c) }, now);
            now += gap;
        }
        now
    }

    #[test]
    fn every_mission_can_be_finished_at_every_level() {
        for name in missions::names() {
            for level in ["easy", "normal", "hard"] {
                let (mut b, mut s) = begin(&[("mission", &name), ("breach_level", level)]);
                let end = play(&mut b, &mut s, Instant::now(), Duration::from_millis(150));
                assert!(s.is_over() && s.failed.is_none(), "{name} {level}");
                let v = b.verdict(&s.summary(end), 5);
                assert_eq!(v[1], ("rank", "S".into()), "{name} {level}");
                assert_eq!(b.clean, b.words.len());
            }
        }
    }

    #[test]
    fn waiting_gets_you_traced_at_the_exact_moment() {
        let (mut b, mut s) = begin(&[]);
        let t0 = Instant::now();
        let c = s.target.chars[0];
        press(&mut b, &mut s, Key::Char(c), t0);
        let due = Duration::from_secs_f64(100.0 / b.rate);
        b.on_tick(&mut s, t0 + due - Duration::from_millis(50));
        assert!(s.is_running());
        b.on_tick(&mut s, t0 + due + Duration::from_secs(9));
        assert_eq!(s.failed, Some(Fail::Traced));
        let took = s.elapsed(t0 + due * 2);
        assert!(took.abs_diff(due) < Duration::from_millis(1), "{took:?} {due:?}");
        assert_eq!(b.verdict(&s.summary(t0 + due), 5)[1].1, "none");
    }

    #[test]
    fn the_level_sets_how_slow_is_too_slow() {
        // Without mistakes: 600 ms a key is 20 wpm, 1.2 s is 10.
        let traced = |level, ms| {
            let (mut b, mut s) = begin(&[("breach_level", level), ("mission", "night_ferry")]);
            play(&mut b, &mut s, Instant::now(), Duration::from_millis(ms));
            s.failed == Some(Fail::Traced)
        };
        assert_eq!([traced("easy", 600), traced("hard", 600)], [false, true]);
        assert_eq!([traced("normal", 600), traced("normal", 1200)], [false, true]);
    }

    #[test]
    fn mistakes_raise_the_trace_and_clean_commands_lower_it() {
        let (mut b, mut s) = begin(&[]);
        let t = Instant::now();
        press(&mut b, &mut s, Key::Char('~'), t);
        assert_eq!(b.trace, b.slip);
        press(&mut b, &mut s, Key::Backspace, t);
        b.trace = 50.0;
        let n = b.words[0].end;
        let first: String = b.mission.as_ref().unwrap().steps[0].cmd.clone();
        for c in first.chars() {
            press(&mut b, &mut s, Key::Char(c), t);
        }
        press(&mut b, &mut s, Key::Enter, t);
        // That one had a mistake in it, so no relief.
        assert_eq!((b.step, b.trace, b.console.words.start), (1, 50.0, n));
        let second: String = b.mission.as_ref().unwrap().steps[1].cmd.clone();
        for c in second.chars() {
            press(&mut b, &mut s, Key::Char(c), t);
        }
        press(&mut b, &mut s, Key::Enter, t);
        let relief = RELIEF * 0.6 / b.words.len() as f64;
        assert_eq!((b.step, b.trace), (2, 50.0 - relief));
    }

    #[test]
    fn a_wrong_command_is_not_accepted_and_finished_ones_are_final() {
        let (mut b, mut s) = begin(&[("freedom", "on"), ("confidence", "max")]);
        let t = Instant::now();
        let first: String = b.mission.as_ref().unwrap().steps[0].cmd.clone();
        for c in first.chars() {
            press(&mut b, &mut s, Key::Char(c), t);
        }
        press(&mut b, &mut s, Key::Char('!'), t);
        assert_eq!(press(&mut b, &mut s, Key::Enter, t), Outcome::Blocked);
        assert_eq!(b.step, 0);
        press(&mut b, &mut s, Key::Backspace, t);
        press(&mut b, &mut s, Key::Enter, t);
        assert_eq!(b.step, 1);
        press(&mut b, &mut s, Key::Backspace, t);
        press(&mut b, &mut s, Key::DeleteWord, t);
        assert_eq!(s.current(), b.words[0].end);
    }

    #[test]
    fn wakes_only_when_the_meter_moves() {
        let (mut b, mut s) = begin(&[]);
        let t0 = Instant::now();
        let c = s.target.chars[0];
        press(&mut b, &mut s, Key::Char(c), t0);
        let wait = b.wake(&s, t0).unwrap();
        assert!(wait > Duration::from_millis(300), "{wait:?}");
        let later = t0 + wait + Duration::from_millis(1);
        assert_eq!(b.trace_at(&s, later).floor(), 1.0);
    }

    #[test]
    fn ranks() {
        assert_eq!(rank(score(1.0, 100.0, 0.0), RANKS), 'S');
        assert_eq!(rank(score(1.0, 97.0, 30.0), RANKS), 'A');
        assert_eq!(rank(score(0.0, 50.0, 100.0), RANKS), 'D');
    }
}
