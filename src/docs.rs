//! Help, shell completions and the man page, all from the tables the app runs on.

use crate::app::options;
use crate::config::SETTINGS;
use crate::modes::REGISTRY;
use std::fmt::Write;

pub struct Opt {
    pub short: Option<char>,
    pub long: &'static str,
    /// Name of its value, if it takes one.
    pub value: Option<&'static str>,
    pub help: &'static str,
}

const fn opt(
    short: Option<char>,
    long: &'static str,
    value: Option<&'static str>,
    help: &'static str,
) -> Opt {
    Opt { short, long, value, help }
}

pub static OPTIONS: &[Opt] = &[
    opt(Some('t'), "theme", Some("NAME"), "use a theme"),
    opt(None, "set", Some("KEY=VALUE"), "change a setting for this run"),
    opt(None, "seed", Some("N"), "same text every time"),
    opt(None, "themes", None, "list themes"),
    opt(None, "settings", None, "list settings"),
    opt(None, "completions", Some("SHELL"), "print completions for bash, zsh or fish"),
    opt(None, "man", None, "print the manual page"),
    opt(Some('h'), "help", None, "print this help"),
    opt(Some('V'), "version", None, "print the version"),
];

pub const SHELLS: &[&str] = &["bash", "zsh", "fish"];

const KEYS: &[(&str, &str)] = &[
    ("Up, Down", "change the mode, before typing"),
    ("Left, Right", "change its length, topic, language or level; with Shift, its second setting"),
    ("Tab", "new test (see the quick_restart setting)"),
    ("Ctrl+P", "commands"),
    ("Ctrl+S", "settings"),
    ("Ctrl+R", "history"),
    ("Ctrl+T", "next theme"),
    ("Esc", "stop the test, or quit"),
    ("Ctrl+C", "quit"),
];

pub fn help() -> String {
    let mut s = String::from(
        "A very fast typing trainer for the terminal.\n\n\
         Usage: clackr [MODE] [LENGTH | TOPIC | LANGUAGE | LEVEL] [OPTIONS]\n       \
         clackr custom FILE   (- reads stdin)\n\nModes:\n",
    );
    for m in REGISTRY {
        let _ = writeln!(s, "  {:<8} {}", m.id, m.help);
    }
    s.push_str("\nOptions:\n");
    for o in OPTIONS {
        let short = o.short.map_or("    ".into(), |c| format!("-{c}, "));
        let long = format!("--{} {}", o.long, o.value.unwrap_or(""));
        let _ = writeln!(s, "  {short}{long:<22} {}", o.help);
    }
    s
}

/// What can follow a mode on the command line.
fn values(m: &crate::modes::Info) -> Vec<String> {
    m.amounts.iter().flat_map(|k| options(k)).collect()
}

pub fn completions(shell: &str) -> Option<String> {
    match shell {
        "bash" => Some(bash()),
        "zsh" => Some(zsh()),
        "fish" => Some(fish()),
        _ => None,
    }
}

fn bash() -> String {
    let modes: Vec<&str> = REGISTRY.iter().map(|m| m.id).collect();
    let flags: Vec<String> = OPTIONS
        .iter()
        .flat_map(|o| o.short.map(|c| format!("-{c}")).into_iter().chain([format!("--{}", o.long)]))
        .collect();
    let keys: Vec<String> = SETTINGS.iter().map(|s| format!("{}=", s.key)).collect();
    let mut cases = String::new();
    for m in REGISTRY {
        if m.id == "custom" {
            cases.push_str("        custom) COMPREPLY=($(compgen -f -- \"$cur\")) ;;\n");
        } else if !m.amounts.is_empty() {
            let _ = writeln!(
                cases,
                "        {}) COMPREPLY=($(compgen -W \"{}\" -- \"$cur\")) ;;",
                m.id,
                values(m).join(" ")
            );
        }
    }
    format!(
        r#"# clackr completion for bash
_clackr() {{
    local cur=${{COMP_WORDS[COMP_CWORD]}} prev=${{COMP_WORDS[COMP_CWORD-1]}} mode= w
    case $prev in
        -t|--theme) COMPREPLY=($(compgen -W "$(clackr --themes 2>/dev/null)" -- "$cur")); return ;;
        --set) COMPREPLY=($(compgen -W "{keys}" -- "$cur")); compopt -o nospace 2>/dev/null; return ;;
        --completions) COMPREPLY=($(compgen -W "{shells}" -- "$cur")); return ;;
        --seed) return ;;
    esac
    if [[ $cur == -* ]]; then
        COMPREPLY=($(compgen -W "{flags}" -- "$cur"))
        return
    fi
    for w in "${{COMP_WORDS[@]:1:COMP_CWORD-1}}"; do
        case " {modes} " in *" $w "*) mode=$w; break ;; esac
    done
    case $mode in
        "") COMPREPLY=($(compgen -W "{modes}" -- "$cur")) ;;
{cases}    esac
}}
complete -F _clackr clackr
"#,
        keys = keys.join(" "),
        shells = SHELLS.join(" "),
        flags = flags.join(" "),
        modes = modes.join(" "),
    )
}

/// Safe inside single quotes and `[...]` in zsh, and in fish.
fn quoted(s: &str) -> String {
    s.replace(['\'', '[', ']', '\\'], "").replace(':', "\\:")
}

fn zsh() -> String {
    let mut opts = String::new();
    for o in OPTIONS {
        let action = match o.long {
            "theme" => ":theme:_clackr_themes",
            "set" => ":setting:_clackr_settings",
            "completions" => ":shell:(bash zsh fish)",
            "seed" => ":number:",
            _ => "",
        };
        let help = quoted(o.help);
        if let Some(c) = o.short {
            let _ = writeln!(opts, "        '-{c}[{help}]{action}' \\");
        }
        let _ = writeln!(opts, "        '--{}[{help}]{action}' \\", o.long);
    }
    let modes: String =
        REGISTRY.iter().map(|m| format!("        '{}:{}'\n", m.id, quoted(m.help))).collect();
    let keys: String =
        SETTINGS.iter().map(|s| format!("        '{}:{}'\n", s.key, quoted(s.help))).collect();
    let mut cases = String::new();
    for m in REGISTRY {
        if m.id == "custom" {
            cases.push_str("        custom) _files ;;\n");
        } else if !m.amounts.is_empty() {
            let _ = writeln!(cases, "        {}) compadd -- {} ;;", m.id, values(m).join(" "));
        }
    }
    format!(
        r#"#compdef clackr
_clackr_themes() {{
    compadd -- ${{(f)"$(clackr --themes 2>/dev/null)"}}
}}
_clackr_settings() {{
    local -a keys=(
{keys}    )
    _describe -t settings setting keys -S '='
}}
_clackr_modes() {{
    local -a modes=(
{modes}    )
    _describe -t modes mode modes
}}
_clackr_values() {{
    case $line[1] in
{cases}    esac
}}
_clackr() {{
    local -a line
    _arguments -s \
{opts}        '1:mode:_clackr_modes' \
        '*::value:_clackr_rest'
}}
_clackr_rest() {{
    _clackr_values
}}
if [[ $funcstack[1] == _clackr ]]; then
    _clackr "$@"
else
    compdef _clackr clackr
fi
"#
    )
}

fn fish() -> String {
    let mut s = String::from("# clackr completion for fish\ncomplete -c clackr -f\n");
    let modes: Vec<&str> = REGISTRY.iter().map(|m| m.id).collect();
    let seen = modes.join(" ");
    for m in REGISTRY {
        let help = quoted(m.help);
        let _ = writeln!(
            s,
            "complete -c clackr -n 'not __fish_seen_subcommand_from {seen}' -a {} -d '{help}'",
            m.id
        );
        let when = format!("-n '__fish_seen_subcommand_from {}'", m.id);
        if m.id == "custom" {
            let _ = writeln!(s, "complete -c clackr {when} -F");
        } else if !m.amounts.is_empty() {
            let _ = writeln!(s, "complete -c clackr {when} -a '{}'", values(m).join(" "));
        }
    }
    for o in OPTIONS {
        let short = o.short.map_or(String::new(), |c| format!(" -s {c}"));
        let arg = match o.long {
            "theme" => " -x -a '(clackr --themes 2>/dev/null)'".into(),
            "set" => {
                let keys: Vec<String> = SETTINGS.iter().map(|s| format!("{}=", s.key)).collect();
                format!(" -x -a '{}'", keys.join(" "))
            }
            "completions" => format!(" -x -a '{}'", SHELLS.join(" ")),
            _ if o.value.is_some() => " -x".into(),
            _ => String::new(),
        };
        let _ = writeln!(s, "complete -c clackr{short} -l {}{arg} -d '{}'", o.long, quoted(o.help));
    }
    s
}

/// Text in a man page.
fn roff(s: &str) -> String {
    let s = s.replace('\\', "\\e").replace('-', "\\-");
    // A leading dot or quote would be a request.
    if s.starts_with(['.', '\'']) { format!("\\&{s}") } else { s }
}

pub fn man() -> String {
    let mut s =
        format!(".TH CLACKR 1 \"\" \"clackr {}\" \"User Commands\"\n", roff(crate::VERSION));
    let entry = |s: &mut String, tag: &str, text: &str| {
        let _ = writeln!(s, ".TP\n{tag}\n{}", roff(text));
    };
    s.push_str(".SH NAME\nclackr \\- a very fast typing trainer for the terminal\n");
    s.push_str(
        ".SH SYNOPSIS\n.B clackr\n[\\fIMODE\\fR] [\\fILENGTH\\fR | \\fITOPIC\\fR | \
         \\fILANGUAGE\\fR | \\fILEVEL\\fR] [\\fIOPTIONS\\fR]\n.br\n.B clackr custom\n\\fIFILE\\fR\n",
    );
    s.push_str(".SH DESCRIPTION\nWithout arguments, starts the mode used last.\n.SH MODES\n");
    for m in REGISTRY {
        let mut text = m.help.to_string();
        if !m.amounts.is_empty() {
            let _ = write!(text, " (settings: {})", m.amounts.join(", "));
        }
        entry(&mut s, &format!("\\fB{}\\fR", m.id), &text);
    }
    s.push_str(".SH OPTIONS\n");
    for o in OPTIONS {
        let short = o.short.map_or(String::new(), |c| format!("\\fB\\-{c}\\fR, "));
        let value = o.value.map_or(String::new(), |v| format!(" \\fI{v}\\fR"));
        entry(&mut s, &format!("{short}\\fB\\-\\-{}\\fR{value}", roff(o.long)), o.help);
    }
    s.push_str(".SH KEYS\n");
    for (k, text) in KEYS {
        entry(&mut s, &format!("\\fB{}\\fR", roff(k)), text);
    }
    s.push_str(".SH SETTINGS\n");
    let default = crate::config::Config::default();
    for x in SETTINGS {
        let mut text = format!("{}.", x.help);
        let list = (x.choices)();
        if !list.is_empty() {
            let _ = write!(text, " One of: {}.", list.join(", "));
        }
        let now = (x.get)(&default);
        if !now.is_empty() {
            let _ = write!(text, " Default: {now}.");
        }
        entry(&mut s, &format!("\\fB{}\\fR", x.key), &text);
    }
    s.push_str(".SH FILES\n");
    for (f, text) in [
        ("~/.config/clackr/config.toml", "settings"),
        ("~/.config/clackr/themes/NAME.toml", "your themes"),
        ("~/.config/clackr/words/NAME.txt", "your word lists"),
        ("~/.config/clackr/code/NAME.txt", "your code"),
        ("~/.config/clackr/breach/NAME.toml", "your missions"),
        ("~/.config/clackr/cadence/NAME.toml", "your tracks"),
        (
            "~/.config/clackr/songs/NAME.lrc",
            "your timed lyrics, with NAME.mp3 or NAME.wav next to them",
        ),
        ("~/.local/share/clackr/history.jsonl", "results"),
        ("~/.cache/clackr", "paragraphs from the web"),
    ] {
        entry(&mut s, &format!("\\fI{}\\fR", roff(f)), text);
    }
    s.push_str(".SH ENVIRONMENT\n");
    for (v, text) in [
        ("XDG_CONFIG_HOME, XDG_DATA_HOME, XDG_CACHE_HOME", "used in place of the folders above"),
        ("NO_COLOR", "turns colors off"),
    ] {
        entry(&mut s, &format!("\\fB{v}\\fR"), text);
    }
    s.push_str(
        ".SH NETWORK\nOnly web mode uses the network, and not when the offline setting is on.\n",
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_documented() {
        let (h, m) = (help(), man());
        for x in REGISTRY {
            assert!(h.contains(x.help) && m.contains(x.id));
            for shell in SHELLS {
                assert!(completions(shell).unwrap().contains(x.id), "{shell}");
            }
        }
        for o in OPTIONS {
            assert!(h.contains(o.long) && m.contains(o.help));
            for shell in SHELLS {
                assert!(completions(shell).unwrap().contains(o.long), "{shell} {}", o.long);
            }
        }
        for s in SETTINGS {
            assert!(m.contains(&format!("\\fB{}\\fR", s.key)));
        }
        assert_eq!(completions("tcsh"), None);
    }

    #[test]
    fn help_fits_a_terminal() {
        for l in help().lines() {
            assert!(l.chars().count() <= 80, "{l}");
        }
    }

    #[test]
    fn roff_escapes() {
        assert_eq!(roff(".a-b\\"), "\\&.a\\-b\\e");
    }
}
