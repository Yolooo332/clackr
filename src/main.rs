use clackr::app::App;
use clackr::config::{self, Config, Persist, SETTINGS};
use clackr::content::{code, missions, tracks};
use clackr::ui::term::{self, FrameWriter};
use clackr::ui::theme::{self, Depth};
use clackr::{docs, modes};
use lexopt::prelude::*;
use ratatui::backend::CrosstermBackend;
use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;
use std::time::Instant;

enum Cmd {
    Run,
    Print(String),
    Startup,
}

struct Args {
    cmd: Cmd,
    /// What is in the config file.
    saved: Config,
    /// The same with this run's options applied.
    cfg: Config,
    warnings: Vec<String>,
    seed: Option<u64>,
    /// Text for custom mode.
    text: Option<String>,
}

fn args() -> Result<Args, String> {
    let (cfg, warnings) = Config::load();
    let mut a = Args { cmd: Cmd::Run, saved: cfg.clone(), cfg, warnings, seed: None, text: None };
    let mut p = lexopt::Parser::from_env();
    let e = |e: lexopt::Error| e.to_string();
    let mut named = false;
    while let Some(arg) = p.next().map_err(e)? {
        match arg {
            Short('h') | Long("help") => a.cmd = Cmd::Print(docs::help()),
            Short('V') | Long("version") => {
                a.cmd = Cmd::Print(format!("{} {}\n", clackr::NAME, clackr::VERSION));
            }
            Short('t') | Long("theme") => {
                a.cfg.theme = p.value().map_err(e)?.to_string_lossy().into();
            }
            Long("set") => {
                let v = p.value().map_err(e)?.to_string_lossy().into_owned();
                let (k, v) = v.split_once('=').ok_or("--set needs KEY=VALUE")?;
                a.cfg.set(k, v)?;
            }
            Long("seed") => a.seed = Some(p.value().map_err(e)?.parse().map_err(e)?),
            Long("themes") => {
                a.cmd = Cmd::Print(theme::names().into_iter().map(|n| format!("{n}\n")).collect());
            }
            Long("settings") => {
                a.cmd = Cmd::Print(
                    SETTINGS
                        .iter()
                        .map(|s| format!("{:<15} {:<10} {}\n", s.key, (s.get)(&a.cfg), s.help))
                        .collect(),
                );
            }
            Long("completions") => {
                let shell = p.value().map_err(e)?.to_string_lossy().into_owned();
                let text = docs::completions(&shell).ok_or_else(|| {
                    format!("no completions for `{shell}` (try {})", docs::SHELLS.join(", "))
                })?;
                a.cmd = Cmd::Print(text);
            }
            Long("man") => a.cmd = Cmd::Print(docs::man()),
            Long("bench-latency") => a.cmd = Cmd::Print(clackr::ui::bench::latency()),
            Long("bench-startup") => a.cmd = Cmd::Startup,
            Value(v) => {
                let v = v.to_string_lossy().into_owned();
                if std::mem::replace(&mut named, true) {
                    let m = modes::find(&a.cfg.mode).ok_or("unknown mode")?;
                    if m.id == "custom" {
                        a.text = Some(read_text(&v)?);
                    } else {
                        place(&mut a.cfg, m, &v)?;
                    }
                } else if modes::find(&v).is_some() {
                    a.cfg.mode = v;
                } else if v.parse::<u32>().is_ok()
                    && let Some(m) = modes::find(&a.cfg.mode)
                {
                    place(&mut a.cfg, m, &v)?;
                } else {
                    return Err(format!("no mode `{v}`; see clackr --help"));
                }
            }
            other => return Err(other.unexpected().to_string()),
        }
    }
    Ok(a)
}

/// Give `v` to the first of the mode's settings that takes it.
fn place(cfg: &mut Config, m: &modes::Info, v: &str) -> Result<(), String> {
    let mut why = Vec::new();
    for key in m.amounts {
        // Any text is valid for these, so check that there is such a thing.
        let names = match *key {
            "code_language" => code::PACK.names(),
            "mission" => missions::names(),
            "track" => tracks::names(),
            _ => Vec::new(),
        };
        let r = if names.is_empty() || names.iter().any(|n| n == v) {
            cfg.set(key, v)
        } else {
            Err(format!("`{v}` is not valid for `{key}` (try {})", names.join(", ")))
        };
        match r {
            Ok(()) => return Ok(()),
            Err(e) => why.push(e),
        }
    }
    if why.is_empty() {
        why.push(format!("{} takes no options", m.id));
    }
    Err(why.join("\n        "))
}

/// Most of a text that is read, in bytes.
const MAX_TEXT: u64 = 1 << 20;

fn read_text(path: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    let r = if path == "-" {
        std::io::stdin().take(MAX_TEXT).read_to_end(&mut bytes)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(MAX_TEXT).read_to_end(&mut bytes))
    };
    r.map_err(|e| format!("{path}: {e}"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// After text was piped in, read keys from the terminal itself. Its real name is
/// used because macOS cannot wait for input on /dev/tty.
#[cfg(unix)]
fn keys_from_terminal() -> Result<(), String> {
    let e = |e: rustix::io::Errno| format!("no terminal to read keys from: {e}");
    let name = rustix::termios::ttyname(std::io::stdout(), Vec::new()).map_err(e)?;
    let path = name.to_str().map_err(|e| e.to_string())?;
    let tty = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| format!("{path}: {e}"))?;
    rustix::stdio::dup2_stdin(tty).map_err(e)
}

/// On Windows keys never come from stdin, but from the console.
#[cfg(not(unix))]
fn keys_from_terminal() -> Result<(), String> {
    Ok(())
}

fn run(a: Args, t0: Instant) -> Result<(), String> {
    let startup = matches!(a.cmd, Cmd::Startup);
    if let Cmd::Print(s) = &a.cmd {
        // A closed pipe, as in `clackr --man | head`, is not an error.
        let _ = std::io::stdout().write_all(s.as_bytes());
        return Ok(());
    }
    if !std::io::stdout().is_terminal() || (a.text.is_none() && !std::io::stdin().is_terminal()) {
        return Err("clackr needs a terminal".into());
    }
    if !std::io::stdin().is_terminal() {
        keys_from_terminal()?;
    }
    let started = a.cfg.clone();
    let mut app = App::new(a.cfg, Depth::detect(|k| std::env::var(k).ok()), a.seed);
    if let Some(text) = a.text {
        app.set_text(text);
    }
    #[cfg(feature = "net")]
    app.set_web(clackr::content::web::Pool::open(
        config::cache_dir(),
        Some(std::sync::Arc::new(clackr::content::wikipedia::Wikipedia)),
    ));
    // A file we could not fully read is left for its owner to fix.
    if a.warnings.is_empty() {
        app.persist = Some(Persist { saved: a.saved, started });
    }
    if let Some(w) = a.warnings.first() {
        app.warn(w.clone());
    }
    let io = |e: std::io::Error| e.to_string();
    term::install_panic_hook();
    let guard = term::Guard::enter().map_err(io)?;
    let out = output()?;
    let mut t = term::Terminal::new(CrosstermBackend::new(FrameWriter::new(out))).map_err(io)?;
    if startup {
        app.flush(&mut t).map_err(io)?;
        let took = t0.elapsed();
        drop(guard);
        println!("main to first frame: {:.2} ms", took.as_secs_f64() * 1e3);
        return Ok(());
    }
    let result = app.run(&mut t, config::data_dir().map(|d| d.join("history.jsonl")));
    drop(guard);
    app.save();
    result.map_err(io)?;
    Ok(())
}

/// A second, unbuffered handle to stdout.
#[cfg(unix)]
fn output() -> Result<std::fs::File, String> {
    use std::os::fd::AsFd;
    let fd = std::io::stdout().as_fd().try_clone_to_owned().map_err(|e| e.to_string())?;
    Ok(fd.into())
}

/// The console takes UTF-16, which std takes care of. Frames have no line
/// breaks in them, so its buffer passes them on whole.
#[cfg(not(unix))]
fn output() -> Result<std::io::Stdout, String> {
    Ok(std::io::stdout())
}

fn main() -> ExitCode {
    let t0 = Instant::now();
    match args().and_then(|a| run(a, t0)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("clackr: {e}");
            ExitCode::FAILURE
        }
    }
}
