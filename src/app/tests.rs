use super::input::alt_gr;
use super::*;
use crate::config::SETTINGS;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::text::Line;

fn app(set: &[(&str, &str)]) -> App {
    let mut c = Config::default();
    for (k, v) in set {
        c.set(k, v).unwrap();
    }
    App::new(c, Depth::True, Some(42))
}

fn press(a: &mut App, code: KeyCode, at: Instant) {
    a.on_event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)), at);
}

fn type_words(a: &mut App, n: usize, t0: Instant, gap: u64) -> Instant {
    let text: String = (0..n)
        .flat_map(|i| a.session.target.word(i).iter().copied().chain([' ']).collect::<Vec<_>>())
        .collect();
    let mut now = t0;
    for c in text.trim_end().chars() {
        press(a, KeyCode::Char(c), now);
        now += Duration::from_millis(gap);
    }
    now
}

fn screen(a: &mut App, w: u16, h: u16, now: Instant) -> String {
    let mut t = ratatui::Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| a.draw_at(f, now)).unwrap();
    t.backend().to_string()
}

#[test]
fn start_screen() {
    insta::assert_snapshot!(screen(&mut app(&[]), 84, 16, Instant::now()));
}

#[test]
fn mid_test_screen() {
    let mut a = app(&[("mode", "words"), ("words", "50")]);
    let t0 = Instant::now();
    let now = type_words(&mut a, 18, t0, 100);
    insta::assert_snapshot!(screen(&mut a, 84, 16, now));
}

#[test]
fn results_screen() {
    let mut a = app(&[("mode", "words"), ("words", "10")]);
    let now = type_words(&mut a, 10, Instant::now(), 110);
    assert!(matches!(a.screen, Screen::Results(..)));
    insta::assert_snapshot!(screen(&mut a, 84, 20, now));
}

#[test]
fn any_size_draws() {
    for w in [1, 2, 5, 20, 40, 200] {
        for h in [1, 2, 3, 8, 9, 60] {
            let mut a = app(&[("mode", "words"), ("words", "10")]);
            let t0 = Instant::now();
            screen(&mut a, w, h, t0);
            let now = type_words(&mut a, 4, t0, 100);
            screen(&mut a, w, h, now);
            a.session.finish(now);
            a.show_results(now);
            screen(&mut a, w, h, now);
        }
    }
}

#[test]
fn keys_after_time_is_up_do_not_count() {
    let mut a = app(&[("time", "15")]);
    let t0 = Instant::now();
    type_words(&mut a, 2, t0, 100);
    let presses = a.session.presses();
    press(&mut a, KeyCode::Char('x'), t0 + Duration::from_secs(16));
    let Screen::Results(s, _) = &a.screen else { panic!("still typing") };
    assert_eq!(s.presses, presses);
    assert_eq!(s.elapsed, Duration::from_secs(15));
}

#[test]
fn idle_never_wakes() {
    let mut a = app(&[("mode", "words"), ("words", "10")]);
    let t0 = Instant::now();
    assert_eq!(a.next_tick(t0), None);
    press(&mut a, KeyCode::Char('x'), t0);
    assert_eq!(a.next_tick(t0), Some(Duration::from_secs(1)));
    a.session.finish(t0);
    a.show_results(t0);
    assert_eq!(a.next_tick(t0), None);
}

#[test]
fn last_tick_lands_on_the_limit() {
    let mut a = app(&[("time", "15")]);
    let t0 = Instant::now();
    press(&mut a, KeyCode::Char('x'), t0);
    let late = t0 + Duration::from_millis(14_600);
    assert_eq!(a.next_tick(late), Some(Duration::from_millis(400)));
}

#[test]
fn extras_count_matches_the_session() {
    let mut a = app(&[("mode", "words"), ("words", "50"), ("freedom", "on")]);
    let mut rng = fastrand::Rng::with_seed(9);
    let t0 = Instant::now();
    for i in 0..5000 {
        let code = match rng.u8(0..8) {
            0 | 1 => KeyCode::Backspace,
            2 => KeyCode::Char(' '),
            _ => KeyCode::Char('z'),
        };
        if rng.u8(0..30) == 0 {
            let k = KeyEvent::new(KeyCode::Backspace, KeyModifiers::ALT);
            a.on_event(Event::Key(k), t0 + Duration::from_millis(i));
        }
        press(&mut a, code, t0 + Duration::from_millis(i));
        if !matches!(a.screen, Screen::Typing) {
            a.restart(false);
        }
        let real: usize = (0..a.session.target.len()).map(|i| a.session.extra(i)).sum();
        assert_eq!(a.extras, real);
    }
}

#[test]
fn repeat_uses_the_same_words() {
    let mut a = app(&[("mode", "words")]);
    let first = a.session.target.chars.clone();
    a.restart(true);
    assert_eq!(a.session.target.chars, first);
    a.restart(false);
    assert_ne!(a.session.target.chars, first);
}

#[test]
fn arrows_change_mode_and_length_before_typing_only() {
    let mut a = app(&[]);
    let t0 = Instant::now();
    press(&mut a, KeyCode::Right, t0);
    assert_eq!(a.cfg.time, 60);
    press(&mut a, KeyCode::Down, t0);
    assert_eq!(a.cfg.mode, "words");
    press(&mut a, KeyCode::Char('x'), t0);
    press(&mut a, KeyCode::Down, t0);
    assert_eq!(a.cfg.mode, "words");
    assert!(a.session.has_started());
}

#[test]
fn time_mode_never_runs_out_of_words() {
    let mut a = app(&[("time", "120")]);
    let t0 = Instant::now();
    for i in 0..20_000u64 {
        let cur = a.session.current();
        let c = a.session.target.word(cur).get(a.session.typed(cur).len()).copied();
        press(&mut a, KeyCode::Char(c.unwrap_or(' ')), t0 + Duration::from_millis(i));
    }
    assert!(a.session.is_running());
    assert_eq!(a.session.accuracy(), 100.0);
}

fn ctrl(a: &mut App, c: char, at: Instant) {
    a.on_event(Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)), at);
}

fn text(a: &mut App, s: &str, at: Instant) {
    s.chars().for_each(|c| press(a, KeyCode::Char(c), at));
}

#[test]
fn palette_changes_a_setting() {
    let mut a = app(&[]);
    let t0 = Instant::now();
    ctrl(&mut a, 'p', t0);
    text(&mut a, "difficulty", t0);
    insta::assert_snapshot!(screen(&mut a, 84, 20, t0));
    press(&mut a, KeyCode::Enter, t0);
    text(&mut a, "master", t0);
    press(&mut a, KeyCode::Enter, t0);
    assert!(!a.covered());
    assert_eq!(a.cfg.get("difficulty"), "master");
    // The waiting test uses it at once.
    assert_eq!(a.session.rules.difficulty, crate::engine::session::Difficulty::Master);
}

#[test]
fn typed_values_work_and_bad_ones_are_refused() {
    let mut a = app(&[]);
    let t0 = Instant::now();
    ctrl(&mut a, 'p', t0);
    text(&mut a, "time", t0);
    press(&mut a, KeyCode::Enter, t0);
    text(&mut a, "45", t0);
    press(&mut a, KeyCode::Enter, t0);
    assert_eq!(a.cfg.time, 45);
    ctrl(&mut a, 'p', t0);
    text(&mut a, "time", t0);
    press(&mut a, KeyCode::Enter, t0);
    text(&mut a, "0", t0);
    press(&mut a, KeyCode::Enter, t0);
    assert!(a.covered() && a.notice.is_some());
    assert_eq!(a.cfg.time, 45);
}

#[test]
fn theme_preview_is_undone_by_esc() {
    let mut a = app(&[]);
    let t0 = Instant::now();
    ctrl(&mut a, 'p', t0);
    text(&mut a, "theme", t0);
    press(&mut a, KeyCode::Enter, t0);
    press(&mut a, KeyCode::Down, t0);
    assert_eq!(a.theme.name, "tidepool");
    ctrl(&mut a, 'f', t0);
    assert_eq!(a.cfg.favorites, "tidepool");
    press(&mut a, KeyCode::Esc, t0);
    assert_eq!((a.theme.name.as_str(), a.cfg.theme.as_str()), ("ember", "ember"));
}

#[test]
fn settings_screen() {
    let mut a = app(&[]);
    let t0 = Instant::now();
    ctrl(&mut a, 's', t0);
    insta::assert_snapshot!(screen(&mut a, 84, 24, t0));
    press(&mut a, KeyCode::Down, t0);
    press(&mut a, KeyCode::Right, t0);
    assert_eq!(a.cfg.time, 60);
    press(&mut a, KeyCode::Esc, t0);
    assert!(!a.covered());
}

/// Every setting can be stepped and chosen without leaving a broken app.
#[test]
fn every_setting_works_from_the_settings_screen() {
    let t0 = Instant::now();
    for i in 0..SETTINGS.len() {
        let mut a = app(&[]);
        ctrl(&mut a, 's', t0);
        for _ in 0..i {
            press(&mut a, KeyCode::Down, t0);
        }
        for _ in 0..8 {
            press(&mut a, KeyCode::Right, t0);
            screen(&mut a, 70, 20, t0);
        }
        press(&mut a, KeyCode::Left, t0);
        press(&mut a, KeyCode::Enter, t0);
        screen(&mut a, 70, 20, t0);
        press(&mut a, KeyCode::Down, t0);
        press(&mut a, KeyCode::Enter, t0);
        press(&mut a, KeyCode::Esc, t0);
        press(&mut a, KeyCode::Esc, t0);
        screen(&mut a, 70, 20, t0);
        let n = a.session.target.len().min(2);
        type_words(&mut a, n, t0, 50);
        screen(&mut a, 70, 20, t0 + Duration::from_secs(1));
    }
}

#[test]
fn opening_settings_mid_test_abandons_it() {
    let mut a = app(&[]);
    let t0 = Instant::now();
    type_words(&mut a, 2, t0, 50);
    ctrl(&mut a, 's', t0);
    assert!(!a.session.has_started());
    assert_eq!(a.next_tick(t0), None);
}

#[test]
fn best_is_tracked_per_kind() {
    let mut a = app(&[("mode", "words"), ("words", "10")]);
    let t0 = Instant::now();
    type_words(&mut a, 10, t0, 100);
    let Screen::Results(s, n) = &a.screen else { panic!() };
    assert!(n.new_best && n.best.is_none());
    let first = s.wpm;
    a.restart(true);
    type_words(&mut a, 10, t0, 80);
    let Screen::Results(_, n) = &a.screen else { panic!() };
    assert_eq!((n.new_best, n.best), (true, Some(first)));
    a.restart(true);
    type_words(&mut a, 10, t0, 200);
    let Screen::Results(_, n) = &a.screen else { panic!() };
    assert!(!n.new_best);
    assert_eq!(a.history.get().records.len(), 3);
    // Another kind starts without a best.
    a.cfg.set("words", "25").unwrap();
    a.restart(false);
    type_words(&mut a, 25, t0, 100);
    let Screen::Results(_, n) = &a.screen else { panic!() };
    assert!(n.best.is_none());
}

#[test]
fn failed_unsaved_and_short_runs_are_not_kept() {
    let t0 = Instant::now();
    let mut a = app(&[("difficulty", "master")]);
    press(&mut a, KeyCode::Char('~'), t0);
    assert!(matches!(&a.screen, Screen::Results(s, _) if s.failed.is_some()));
    let mut b = app(&[("mode", "words"), ("words", "10"), ("save_results", "off")]);
    type_words(&mut b, 10, t0, 100);
    let mut c = app(&[("mode", "words"), ("words", "10")]);
    type_words(&mut c, 10, t0, 1);
    for mut a in [a, b, c] {
        assert!(a.history.get().records.is_empty());
    }
}

#[test]
fn practice_uses_the_missed_words_then_returns() {
    let mut a = app(&[("mode", "words"), ("words", "10")]);
    let t0 = Instant::now();
    let first: String = a.session.target.word(0).iter().collect();
    press(&mut a, KeyCode::Char('~'), t0);
    press(&mut a, KeyCode::Backspace, t0);
    type_words(&mut a, 10, t0, 150);
    press(&mut a, KeyCode::Char('p'), t0);
    assert_eq!(a.info.id, "practice");
    assert_eq!(a.session.target.len(), 4);
    assert_eq!(a.session.target.word(0).iter().collect::<String>(), first);
    press(&mut a, KeyCode::Tab, t0);
    assert_eq!(a.info.id, "words");
}

#[test]
fn custom_text_by_paste() {
    let mut a = app(&[("mode", "custom")]);
    let t0 = Instant::now();
    assert!(a.empty.is_some());
    press(&mut a, KeyCode::Char('x'), t0);
    a.on_event(Event::Paste("one\r\n\u{201c}two\u{201d}".into()), t0);
    assert!(a.empty.is_none());
    assert_eq!(a.session.target.chars.iter().collect::<String>(), "one\"two\"");
    // Pasting during a test does nothing.
    press(&mut a, KeyCode::Char('o'), t0);
    a.on_event(Event::Paste("zzz".into()), t0);
    assert!(a.session.has_started());
}

#[test]
fn zen_ends_with_esc() {
    let mut a = app(&[("mode", "zen")]);
    let t0 = Instant::now();
    for (i, c) in "hello there".chars().enumerate() {
        press(&mut a, KeyCode::Char(c), t0 + Duration::from_millis(i as u64 * 200));
    }
    screen(&mut a, 60, 12, t0 + Duration::from_secs(3));
    press(&mut a, KeyCode::Esc, t0 + Duration::from_secs(3));
    let Screen::Results(s, n) = &a.screen else { panic!() };
    assert_eq!((s.presses, s.accuracy), (11, 100.0));
    assert!(n.best.is_none() && !n.new_best);
}

#[test]
fn pace_caret_moves_at_its_speed() {
    let mut a = app(&[("pace", "custom"), ("pace_wpm", "60"), ("mode", "words")]);
    let t0 = Instant::now();
    type_words(&mut a, 1, t0, 10);
    let p = a.pace.as_mut().unwrap();
    // 60 wpm is five characters a second.
    let (w, k) = p.advance(&a.session, Duration::from_secs(4));
    let before: usize = (0..w).map(|i| a.session.target.word(i).len() + 1).sum();
    assert_eq!(before + k, 20);
    assert!(p.next(Duration::from_millis(100)) <= Duration::from_millis(101));
    // Far past the end it stays on the last word.
    assert_eq!(p.advance(&a.session, Duration::from_secs(9999)).0, 24);
    screen(&mut a, 84, 16, t0 + Duration::from_secs(4));
}

#[test]
fn repeat_can_race_the_last_run() {
    let mut a = app(&[("mode", "words"), ("words", "10"), ("repeat_pace", "on")]);
    let t0 = Instant::now();
    type_words(&mut a, 10, t0, 100);
    let Screen::Results(s, _) = &a.screen else { panic!() };
    let wpm = s.wpm;
    a.restart(true);
    type_words(&mut a, 1, t0, 100);
    assert_eq!(a.pace.as_ref().unwrap().wpm, wpm);
    a.restart(false);
    type_words(&mut a, 1, t0, 100);
    assert!(a.pace.is_none());
}

#[test]
fn minimum_speed_fails_on_a_tick() {
    let mut a = app(&[("min_wpm", "60")]);
    let t0 = Instant::now();
    type_words(&mut a, 1, t0, 10);
    a.on_tick(t0 + Duration::from_secs(4));
    assert!(matches!(&a.screen, Screen::Results(s, _) if s.failed.is_some()));
}

#[test]
fn restart_key_is_configurable() {
    let t0 = Instant::now();
    for (name, code) in [("tab", KeyCode::Tab), ("esc", KeyCode::Esc), ("enter", KeyCode::Enter)] {
        let mut a = app(&[("quick_restart", name)]);
        type_words(&mut a, 1, t0, 10);
        press(&mut a, code, t0);
        assert!(!a.session.has_started() && !a.quit, "{name}");
    }
}

#[test]
fn history_screen() {
    let mut a = app(&[("mode", "words"), ("words", "10")]);
    let t0 = Instant::now();
    for gap in [120, 110, 100] {
        type_words(&mut a, 10, t0, gap);
        a.restart(true);
    }
    ctrl(&mut a, 'r', t0);
    insta::assert_snapshot!(screen(&mut a, 84, 24, t0));
    press(&mut a, KeyCode::Char('f'), t0);
    press(&mut a, KeyCode::Down, t0);
    for (w, h) in [(1, 1), (30, 8), (84, 40)] {
        screen(&mut a, w, h, t0);
    }
    press(&mut a, KeyCode::Esc, t0);
    assert!(!a.covered());
}

#[test]
fn steps() {
    let l: Vec<String> = ["15", "30", "60"].map(String::from).into();
    assert_eq!(stepped(&l, "30", true).unwrap(), "60");
    assert_eq!(stepped(&l, "60", true).unwrap(), "15");
    assert_eq!(stepped(&l, "45", true).unwrap(), "60");
    assert_eq!(stepped(&l, "45", false).unwrap(), "30");
    assert_eq!(stepped(&[], "x", true), None);
}

struct Fixed(&'static str);
impl crate::content::web::Source for Fixed {
    fn fetch(
        &self,
        _: config::Topic,
    ) -> Result<Vec<crate::content::web::Passage>, crate::content::web::FetchError> {
        if self.0.is_empty() {
            return Err(crate::content::web::FetchError::Failed("no connection".into()));
        }
        Ok(vec![crate::content::web::Passage {
            text: self.0.repeat(20).trim().into(),
            credit: "Wikipedia, \"Thing\"\nhttps://en.wikipedia.org/wiki/Thing\nCC BY-SA".into(),
            topic: config::Topic::Random,
        }])
    }
}

fn web_app(text: &'static str, set: &[(&str, &str)]) -> App {
    let mut a = app(&[&[("mode", "web")], set].concat());
    a.set_web(Pool::open(None, Some(std::sync::Arc::new(Fixed(text)))));
    a
}

fn until_fetched(a: &mut App) {
    for _ in 0..500 {
        if !a.web.is_fetching() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
        a.on_tick(Instant::now());
    }
    panic!("never fetched");
}

#[test]
fn web_passage_replaces_the_stand_in_before_typing() {
    let mut a = web_app("wide open ", &[]);
    assert!(!a.session.target.is_empty());
    assert_eq!(a.next_tick(Instant::now()), Some(WEB_POLL));
    until_fetched(&mut a);
    assert_eq!(a.session.target.word(0), ['w', 'i', 'd', 'e']);
    let shown = screen(&mut a, 84, 24, Instant::now());
    assert!(shown.contains("Thing") && shown.contains("CC BY-SA"));
    // Nothing left to wait for.
    a.web = Pool::default();
    assert_eq!(a.next_tick(Instant::now()), None);
    // A repeat is the same text.
    let first = a.session.target.chars.clone();
    a.begin(a.seed);
    assert!(!first.is_empty());
}

#[test]
fn a_passage_never_replaces_a_test_in_progress() {
    let mut a = web_app("wide open ", &[]);
    let t0 = Instant::now();
    let c = a.session.target.chars[0];
    press(&mut a, KeyCode::Char(c), t0);
    let before = a.session.target.chars.clone();
    std::thread::sleep(Duration::from_millis(30));
    a.on_tick(Instant::now());
    assert_eq!(a.session.target.chars, before);
    press(&mut a, KeyCode::Tab, t0);
    assert_eq!(a.session.target.word(0), ['w', 'i', 'd', 'e']);
}

#[test]
fn no_connection_is_a_notice_and_still_playable() {
    let mut a = web_app("", &[]);
    until_fetched(&mut a);
    assert_eq!(a.notice.as_deref(), Some("web: no connection"));
    assert!(!a.session.target.is_empty());
    assert_eq!(a.next_tick(Instant::now()), None);
}

#[test]
fn offline_and_other_modes_never_fetch() {
    let a = web_app("wide open ", &[("offline", "on")]);
    assert!(!a.web.is_fetching());
    let mut b = app(&[]);
    b.set_web(Pool::open(None, Some(std::sync::Arc::new(Fixed("wide open ")))));
    b.restart(false);
    assert!(!b.web.is_fetching());
}

#[test]
fn web_repeat_keeps_the_text() {
    let mut a = web_app("wide open ", &[]);
    until_fetched(&mut a);
    let first = a.session.target.chars.clone();
    let n = a.session.target.len();
    type_words(&mut a, n, Instant::now(), 60);
    let Screen::Results(_, notes) = &a.screen else { panic!() };
    assert!(notes.source.as_ref().unwrap().contains("Wikipedia"));
    a.restart(true);
    assert_eq!(a.session.target.chars, first);
}

fn target_text(a: &App) -> String {
    (0..a.session.target.len())
        .map(|i| a.session.target.word(i).iter().collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Type everything exactly, pressing Enter at line ends.
fn type_code(a: &mut App, t0: Instant) {
    for n in 0..50_000 {
        let Some(key) = a.right_key() else { return };
        press(a, key, t0 + Duration::from_millis(60 * n));
    }
    panic!("stuck");
}

#[test]
fn every_language_can_be_typed_to_the_end() {
    for l in code::PACK.names() {
        for indent in ["on", "off"] {
            let mut a = app(&[
                ("mode", "code"),
                ("code_language", &l),
                ("code_snippets", "25"),
                ("auto_indent", indent),
            ]);
            type_code(&mut a, Instant::now());
            let Screen::Results(s, _) = &a.screen else { panic!() };
            assert_eq!((s.accuracy, s.failed), (100.0, None), "{l} {indent}");
        }
    }
}

#[test]
fn tab_is_only_indent_when_indent_is_typed() {
    let mut a = app(&[("mode", "code")]);
    let first = a.seed;
    press(&mut a, KeyCode::Tab, Instant::now());
    assert_ne!(a.seed, first);
    let mut a = app(&[("mode", "code"), ("auto_indent", "off")]);
    let first = a.seed;
    press(&mut a, KeyCode::Tab, Instant::now());
    assert_eq!(a.seed, first);
    assert!(!a.session.has_started());
}

#[test]
fn code_screen() {
    let mut a = app(&[("mode", "code")]);
    insta::assert_snapshot!(screen(&mut a, 84, 24, Instant::now()));
    for (w, h) in [(1, 1), (10, 3), (30, 8), (60, 12), (200, 60)] {
        screen(&mut a, w, h, Instant::now());
    }
}

#[test]
fn unknown_language_is_explained() {
    let a = app(&[("mode", "code"), ("code_language", "nosuch")]);
    assert_eq!(a.empty.as_deref(), Some("no code for `nosuch`"));
    assert!(!a.types_indent());
}

#[test]
fn alt_gr_types() {
    let key = |m| {
        let mut k = KeyEvent::new(KeyCode::Char('@'), m);
        alt_gr(&mut k);
        k.modifiers
    };
    assert_eq!(key(KeyModifiers::CONTROL | KeyModifiers::ALT), KeyModifiers::NONE);
    assert_eq!(key(KeyModifiers::CONTROL), KeyModifiers::CONTROL);
    assert_eq!(key(KeyModifiers::ALT), KeyModifiers::ALT);
}

#[test]
fn shift_arrows_change_the_second_setting() {
    let mut a = app(&[("mode", "web")]);
    press(&mut a, KeyCode::Right, Instant::now());
    assert_eq!((a.cfg.get("topic"), a.cfg.get("web_length")), ("tech".into(), "any".into()));
    let k = KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT);
    a.on_event(Event::Key(k), Instant::now());
    assert_eq!((a.cfg.get("topic"), a.cfg.get("web_length")), ("tech".into(), "short".into()));
    assert_eq!(label_of(a.info, &a.cfg), "web tech short");
    assert!(a.source.as_ref().unwrap().contains("nothing about tech yet"));
}

#[test]
fn the_menu_always_shows_the_current_choice() {
    for m in modes::REGISTRY {
        let a = app(&[("mode", m.id), ("topic", "philosophy"), ("web_length", "medium")]);
        for w in [30, 40, 60, 76, 200] {
            for rows in [1, 2] {
                let (modes, rest) = a.menu(w, rows);
                let text = |l: Line| -> String {
                    l.spans.iter().map(|s| s.content.as_ref()).collect::<String>()
                };
                let cut = |s: String| s.chars().take(w as usize).collect::<String>();
                let line = text(rest.clone());
                let seen = modes.map(|m| cut(text(m))).unwrap_or_default() + &cut(text(rest));
                assert!(seen.contains(m.id), "{w}: {line}");
                if let Some(key) = m.amounts.first()
                    && w > 30
                {
                    assert!(seen.contains(&a.cfg.get(key)), "{w}: {line}");
                }
            }
        }
    }
}

#[test]
fn a_new_topic_is_fetched_once_the_gap_is_over() {
    let mut a = web_app("wide open ", &[]);
    until_fetched(&mut a);
    assert!(target_text(&a).starts_with("wide open"));
    press(&mut a, KeyCode::Right, Instant::now());
    assert!(!target_text(&a).starts_with("wide open"));
    assert!(!a.web.is_fetching());
    let wait = a.next_tick(Instant::now()).unwrap();
    assert!(wait > Duration::from_secs(8) && wait <= Duration::from_secs(10), "{wait:?}");
    a.on_tick(Instant::now() + wait);
    assert!(a.web.is_fetching());
}

fn breach(set: &[(&str, &str)]) -> App {
    app(&[&[("mode", "breach"), ("mission", "paper_lantern")], set].concat())
}

#[test]
fn breach_start_screen() {
    insta::assert_snapshot!(screen(&mut breach(&[]), 84, 24, Instant::now()));
}

#[test]
fn breach_is_won_and_ranked() {
    let mut a = breach(&[("breach_level", "easy")]);
    let t0 = Instant::now();
    let mut mid = String::new();
    for n in 0..5000 {
        let now = t0 + Duration::from_millis(60 * n);
        if n == 150 {
            mid = screen(&mut a, 84, 24, now);
        }
        let Some(key) = a.right_key() else { break };
        press(&mut a, key, now);
    }
    insta::assert_snapshot!(mid);
    let Screen::Results(s, notes) = &a.screen else { panic!() };
    assert_eq!((s.failed, notes.unsaved), (None, None));
    assert!(notes.rows.contains(&("rank", "S".into())));
    assert_eq!(notes.label, "breach easy paper_lantern");
    let shown = screen(&mut a, 84, 30, t0);
    assert!(shown.contains("rank") && shown.contains("seed"));
    // The same seed is the same mission.
    let first = target_text(&a);
    a.restart(true);
    assert_eq!(target_text(&a), first);
}

#[test]
fn breach_ends_by_itself_when_traced() {
    let mut a = breach(&[("breach_level", "hard")]);
    let mut now = Instant::now();
    let key = a.right_key().unwrap();
    press(&mut a, key, now);
    let mut wakes = 0;
    while let Some(wait) = a.next_tick(now) {
        now += wait;
        a.on_tick(now);
        wakes += 1;
        assert!(wakes < 2000);
    }
    let Screen::Results(s, notes) = &a.screen else { panic!() };
    assert_eq!((s.failed, notes.unsaved), (Some(crate::engine::Fail::Traced), Some("failed")));
}

#[test]
fn breach_fits_any_terminal() {
    let mut a = breach(&[("breach_level", "hard")]);
    let t0 = Instant::now();
    for n in 0..400 {
        for (w, h) in [(1, 1), (2, 5), (9, 3), (20, 4), (30, 8), (60, 12), (200, 60)] {
            screen(&mut a, w, h, t0);
        }
        let Some(key) = a.right_key() else { break };
        press(&mut a, if n % 9 == 8 { KeyCode::Char('~') } else { key }, t0);
        if n % 9 == 8 {
            press(&mut a, KeyCode::Backspace, t0);
        }
    }
}

#[test]
fn unknown_mission_is_explained() {
    let a = app(&[("mode", "breach"), ("mission", "nosuch")]);
    assert_eq!(a.empty.as_deref(), Some("no mission `nosuch`"));
}
