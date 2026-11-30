//! Breach missions: templates filled in from a seed.
//!
//! Everything here is made up. Addresses come only from private and
//! documentation ranges, names only from `.test`, and nothing is ever run.

use crate::config;
use crate::content::{clean, without_romanian};
use fastrand::Rng;
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;

macro_rules! bundled {
    ($($n:literal),+ $(,)?) => {
        &[$(($n, include_str!(concat!("../../data/breach/", $n, ".toml")))),+]
    };
}

const BUNDLED: &[(&str, &str)] = bundled![
    "paper_lantern",
    "cold_relay",
    "glass_harbor",
    "night_ferry",
    "tin_orchard",
    "slow_comet",
];

/// Any of the bundled missions.
pub const RANDOM: &str = "random";

pub fn names() -> Vec<String> {
    let mut v = vec![RANDOM.to_string()];
    v.extend(BUNDLED.iter().map(|(n, _)| n.to_string()));
    v.extend(config::user_files("breach", "toml"));
    v
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    title: String,
    brief: String,
    done: String,
    prompts: HashMap<String, String>,
    step: Vec<StepTemplate>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepTemplate {
    stage: String,
    /// Key in `prompts`.
    at: String,
    goal: String,
    /// Commands that do the same thing; one is used.
    cmd: Vec<String>,
    #[serde(default)]
    out: String,
    /// Lowest level that has this step, 1 to 3.
    #[serde(default = "one")]
    level: u8,
}

fn one() -> u8 {
    1
}

#[derive(Debug)]
pub struct Mission {
    pub title: String,
    pub brief: Vec<String>,
    pub done: String,
    pub steps: Vec<Step>,
}

#[derive(Debug)]
pub struct Step {
    pub stage: String,
    pub prompt: String,
    pub goal: String,
    pub cmd: String,
    pub out: Vec<String>,
}

const MAX_STEPS: usize = 200;
const MAX_CMD: usize = 200;

/// Build a mission. `level` is 1 to 3.
pub fn build(name: &str, level: u8, rng: &mut Rng) -> Result<Mission, String> {
    let name = if name == RANDOM { BUNDLED[rng.usize(..BUNDLED.len())].0 } else { name };
    let text: Cow<'static, str> = match BUNDLED.iter().find(|(n, _)| *n == name) {
        Some((_, t)) => Cow::Borrowed(*t),
        None => Cow::Owned(without_romanian(
            config::user_file("breach", name, "toml")
                .ok_or_else(|| format!("no mission `{name}`"))?,
        )),
    };
    fill(&text, level, rng).map_err(|e| format!("mission `{name}`: {e}"))
}

fn fill(text: &str, level: u8, rng: &mut Rng) -> Result<Mission, String> {
    from(&toml::from_str(text).map_err(|e| e.message().to_string())?, level, rng)
}

fn from(t: &Template, level: u8, rng: &mut Rng) -> Result<Mission, String> {
    let world = world(rng);
    let put = |s: &str| expand(s, &world).map(|s| clean(&s));
    let lines = |s: &str| -> Result<Vec<String>, String> {
        Ok(put(s)?.trim_matches('\n').lines().map(str::to_string).collect())
    };
    let mut steps = Vec::new();
    for s in t.step.iter().take(MAX_STEPS) {
        // Always rolled, so one level's values do not depend on another's steps.
        let pick = rng.usize(..s.cmd.len().max(1));
        if s.level > level {
            continue;
        }
        let cmd = s.cmd.get(pick).ok_or_else(|| format!("no command for \"{}\"", s.goal))?;
        let cmd = put(cmd)?.split_whitespace().collect::<Vec<_>>().join(" ");
        if cmd.is_empty() || cmd.len() > MAX_CMD {
            return Err(format!("the command for \"{}\" is empty or too long", s.goal));
        }
        let prompt = t.prompts.get(&s.at).ok_or_else(|| format!("no prompt `{}`", s.at))?;
        steps.push(Step {
            stage: put(&s.stage)?,
            prompt: put(prompt)?.replace('\n', " "),
            goal: put(&s.goal)?.replace('\n', " "),
            cmd,
            out: lines(&s.out)?,
        });
    }
    if steps.is_empty() {
        return Err("no steps at this level".into());
    }
    let brief = wrap(&put(&t.brief)?, 72);
    Ok(Mission { title: put(&t.title)?, brief, done: put(&t.done)?, steps })
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split_whitespace() {
        match out.last_mut() {
            Some(l) if l.len() + 1 + w.len() <= width => {
                l.push(' ');
                l.push_str(w);
            }
            _ => out.push(w.into()),
        }
    }
    out
}

/// Replace `{name}`. `{{` and `}}` are literal braces.
fn expand(s: &str, world: &HashMap<&'static str, String>) -> Result<String, String> {
    let mut out = String::with_capacity(s.len() + 32);
    let mut rest = s;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        let end = tail.find('}').filter(|e| *e > 0).ok_or("a brace without its pair")?;
        let key = &tail[1..end];
        out.push_str(world.get(key).ok_or_else(|| format!("no value called `{key}`"))?);
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Every value a mission can use.
fn world(rng: &mut Rng) -> HashMap<&'static str, String> {
    let mut w = HashMap::new();
    fn pick<'a>(rng: &mut Rng, list: &[&'a str]) -> &'a str {
        list[rng.usize(..list.len())]
    }

    // People and machines.
    const ORG_A: &[&str] =
        &["Orvane", "Tavrik", "Mundrel", "Quorvex", "Brinmar", "Sallowe", "Drummel", "Veskan"];
    const ORG_B: &[&str] =
        &["Freight", "Orchards", "Harbor", "Archive", "Transit", "Foundry", "Optics", "Mills"];
    let a = pick(rng, ORG_A);
    let b = pick(rng, ORG_B);
    w.insert("org", format!("{a} {b}"));
    w.insert("dom", format!("{}.test", a.to_lowercase()));
    w.insert(
        "op",
        pick(rng, &["wren", "ash", "moth", "juno", "pike", "fennel", "onyx", "rook"]).into(),
    );
    w.insert("box", pick(rng, &["burrow", "attic", "kettle", "lantern", "cellar", "nest"]).into());
    w.insert(
        "user",
        pick(rng, &["mara", "tobin", "ines", "okoro", "lindt", "petra", "sorin", "yusra"]).into(),
    );
    let hosts = [
        "basalt", "heron", "juniper", "cobalt", "thistle", "marble", "osprey", "saffron", "walnut",
        "zephyr",
    ];
    let mut order: Vec<usize> = (0..hosts.len()).collect();
    rng.shuffle(&mut order);
    for (k, i) in ["h_jump", "h_files", "h_rt", "h_db"].into_iter().zip(order) {
        w.insert(k, hosts[i].into());
    }

    // Networks. Hosts on one network never share an address.
    let mut net = |rng: &mut Rng, base: String, cidr, plain, broadcast, names: &[&'static str]| {
        let mut octets: Vec<u8> = (10..250).collect();
        rng.shuffle(&mut octets);
        for (n, o) in names.iter().zip(octets) {
            w.insert(n, format!("{base}.{o}"));
        }
        w.insert(cidr, format!("{base}.0/24"));
        w.insert(plain, format!("{base}.0"));
        w.insert(broadcast, format!("{base}.255"));
    };
    let lan = format!("10.{}.{}", rng.u8(1..255), rng.u8(1..255));
    net(rng, lan.clone(), "lan", "lann", "lanb", &["me", "cam"]);
    let dmz = format!("172.{}.{}", rng.u8(16..32), rng.u8(0..255));
    net(rng, dmz, "dmz", "dmzn", "dmzb", &["jump", "rt"]);
    let core = format!("192.168.{}", rng.u8(2..255));
    net(rng, core, "core", "coren", "coreb", &["files", "db"]);
    let ext = pick(rng, &["192.0.2", "198.51.100", "203.0.113"]);
    net(rng, ext.into(), "ext", "extn", "extb", &["edge", "web", "dns"]);
    w.insert("gw", format!("{lan}.1"));

    // Ports, each from its own range.
    w.insert("p_ssh", rng.u16(2201..2999).to_string());
    w.insert("p_web", rng.u16(8001..8999).to_string());
    w.insert("p_db", rng.u16(5401..5499).to_string());
    w.insert("p_hi", rng.u16(20_000..60_000).to_string());
    let nic = rng.usize(..3);
    w.insert("if", ["eth0", "ens3", "enp2s0"][nic].into());
    w.insert("if2", ["eth1", "ens4", "enp3s0"][nic].into());
    // Locally administered, so they belong to nobody.
    for k in ["mac", "mac2"] {
        let mut m = String::from("02");
        for _ in 0..5 {
            m.push_str(&format!(":{:02x}", rng.u8(..)));
        }
        w.insert(k, m);
    }
    // Private AS numbers.
    let asn = rng.u32(64_512..65_000);
    w.insert("asn", asn.to_string());
    w.insert("asn2", (asn + rng.u32(1..500)).to_string());

    // Things to find.
    w.insert("key", format!("{}_ed25519", pick(rng, &["night", "depot", "spare", "field"])));
    w.insert("dir", pick(rng, &["vault", "north", "annex", "shelf", "depot", "quay"]).into());
    w.insert(
        "file",
        format!(
            "{}_{}",
            pick(rng, &["amber", "delta", "winter", "copper", "tide"]),
            rng.u8(10..99)
        ),
    );
    w.insert("dbn", pick(rng, &["grove", "yield", "cider", "press"]).into());
    let hex = |rng: &mut Rng, n: usize| -> String {
        (0..n).map(|_| char::from(b"0123456789abcdef"[rng.usize(..16)])).collect()
    };
    // A leading letter keeps it a valid host name.
    w.insert("token", format!("{}{}", pick(rng, &["k", "q", "x", "z"]), hex(rng, 5)));
    w.insert("hash", hex(rng, 16));
    w.insert("pid", rng.u16(1200..32_000).to_string());
    let serial = 2_026_010_100 + rng.u32(1..80);
    w.insert("serial", serial.to_string());
    w.insert("serial2", (serial + 1).to_string());
    w.insert("time", format!("{:02}:{:02}", rng.u8(0..24), rng.u8(0..60)));
    w.insert("kb", rng.u16(120..980).to_string());
    w.insert("d1", rng.u8(1..10).to_string());
    for k in ["n1", "n2", "n3", "n4", "n5", "n6"] {
        w.insert(k, rng.u8(10..80).to_string());
    }
    let ms = rng.f64() * 4.0 + 0.4;
    for (k, f) in [("ms1", 1.0), ("ms2", 1.4), ("ms3", 2.1)] {
        w.insert(k, format!("{:.1}", ms * f));
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn all() -> impl Iterator<Item = (&'static str, &'static str, u8)> {
        BUNDLED.iter().flat_map(|(n, t)| (1..=3).map(move |l| (*n, *t, l)))
    }

    /// Dotted quads in `s`.
    fn quads(s: &str) -> Vec<Ipv4Addr> {
        s.split(|c: char| !c.is_ascii_digit() && c != '.')
            .map(|w| w.trim_matches('.'))
            .map(|w| w.split('.').take(4).collect::<Vec<_>>().join("."))
            .filter_map(|w| w.parse().ok())
            .collect()
    }

    fn allowed(a: Ipv4Addr) -> bool {
        let mask = a.octets()[..3] == [255, 255, 255] || a.octets() == [0, 0, 0, 255];
        a.is_private() || a.is_documentation() || mask
    }

    fn texts(m: &Mission) -> Vec<String> {
        let mut v = m.brief.clone();
        v.extend([m.title.clone(), m.done.clone()]);
        for s in &m.steps {
            v.extend([s.stage.clone(), s.prompt.clone(), s.goal.clone(), s.cmd.clone()]);
            v.extend(s.out.clone());
        }
        v
    }

    #[test]
    fn ten_thousand_seeds_are_safe_and_typeable() {
        let list: Vec<Template> = BUNDLED.iter().map(|(_, t)| toml::from_str(t).unwrap()).collect();
        for seed in 0..10_000u64 {
            let level = 1 + (seed % 3) as u8;
            let t = &list[seed as usize / 3 % list.len()];
            let m = from(t, level, &mut Rng::with_seed(seed)).unwrap();
            for t in texts(&m) {
                assert!(t.bytes().all(|b| (32..127).contains(&b)), "{seed}: {t:?}");
                assert!(t.len() <= 74, "{seed}: {} {t}", t.len());
                for a in quads(&t) {
                    assert!(allowed(a), "{seed}: {a} in {t}");
                }
            }
            for s in &m.steps {
                assert!(!s.cmd.contains("  ") && s.cmd.trim() == s.cmd, "{}", s.cmd);
                assert!(s.prompt.len() + s.cmd.len() <= 110, "{}{}", s.prompt, s.cmd);
            }
        }
    }

    #[test]
    fn only_test_domains() {
        for (n, text, level) in all() {
            let m = fill(text, level, &mut Rng::with_seed(3)).unwrap();
            for t in texts(&m) {
                for end in [".com", ".net", ".org", ".io", ".gov", ".edu"] {
                    assert!(!t.contains(end), "{n}: {t}");
                }
            }
        }
    }

    /// Anything a command needs was shown before it was needed.
    #[test]
    fn every_value_is_revealed_before_it_is_used() {
        const FOUND: &[&str] = &[
            "me", "gw", "cam", "jump", "rt", "files", "db", "edge", "web", "dns", "lan", "core",
            "coren", "p_ssh", "p_web", "p_db", "p_hi", "key", "dir", "file", "dbn", "token", "pid",
            "serial", "dom", "asn", "if", "if2",
        ];
        for (n, text, level) in all() {
            for seed in 0..40 {
                let m = fill(text, level, &mut Rng::with_seed(seed)).unwrap();
                let w = world(&mut Rng::with_seed(seed));
                let mut seen = m.brief.join("\n");
                for s in &m.steps {
                    seen.push_str(&format!("\n{}\n{}", s.prompt, s.goal));
                    for k in FOUND {
                        let v = &w[k];
                        // `10.1.2.1` is not used by `10.1.2.13`.
                        let used = words(&s.cmd).any(|x| x == v);
                        // You name your own files.
                        let own = matches!(*k, "file" | "token") && creates(&s.cmd, v);
                        assert!(
                            !used || own || seen.contains(v.as_str()),
                            "{n} {level}: {k} in `{}`",
                            s.cmd
                        );
                    }
                    seen.push_str(&format!("\n{}\n{}", s.cmd, s.out.join("\n")));
                }
            }
        }
    }

    fn words(s: &str) -> impl Iterator<Item = &str> {
        s.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '_' | '/'))
            .flat_map(|w| [w, w.trim_matches('.')].into_iter().chain(w.split('/')))
            .flat_map(|w| {
                [w, w.split_once('.').filter(|_| w.parse::<Ipv4Addr>().is_err()).map_or(w, |x| x.0)]
            })
    }

    fn creates(cmd: &str, v: &str) -> bool {
        cmd.contains(&format!("/{v}.")) || cmd.contains("--log-prefix")
    }

    #[test]
    fn you_only_change_machine_with_a_command_that_does() {
        const MOVES: &[&str] =
            &["ssh ", "exit", "logout", "enable", "configure", "router ", "end", "psql ", "\\q"];
        for (n, text, level) in all() {
            for seed in 0..40 {
                let m = fill(text, level, &mut Rng::with_seed(seed)).unwrap();
                for pair in m.steps.windows(2) {
                    let moved = pair[0].prompt != pair[1].prompt;
                    let can = MOVES.iter().any(|c| pair[0].cmd.starts_with(c));
                    assert_eq!(moved, can, "{n} {level}: `{}` then `{}`", pair[0].cmd, pair[1].cmd);
                }
                let op = world(&mut Rng::with_seed(seed))["op"].clone();
                assert!(m.steps[0].prompt.starts_with(&op), "{n} starts at home");
            }
        }
    }

    #[test]
    fn harder_levels_are_longer() {
        for (n, text) in BUNDLED {
            let len = |l| fill(text, l, &mut Rng::with_seed(1)).unwrap().steps.len();
            assert!(len(1) >= 7 && len(1) < len(2) && len(2) < len(3), "{n}");
        }
    }

    #[test]
    fn same_seed_same_mission() {
        let go = |s| texts(&build(RANDOM, 2, &mut Rng::with_seed(s)).unwrap());
        assert_eq!(go(9), go(9));
        assert_ne!(go(9), go(10));
    }

    #[test]
    fn mistakes_in_a_mission_are_explained() {
        let base =
            "title='t'\nbrief='b'\ndone='d'\n[prompts]\na='$ '\n[[step]]\nstage='s'\ngoal='g'\n";
        let err =
            |tail: &str| fill(&format!("{base}{tail}"), 1, &mut Rng::with_seed(1)).unwrap_err();
        assert!(err("at='a'\ncmd=['x {nope}']").contains("no value called `nope`"));
        assert!(err("at='a'\ncmd=['x {me']").contains("brace"));
        assert!(err("at='b'\ncmd=['x']").contains("no prompt `b`"));
        assert!(err("at='a'\ncmd=[]").contains("no command"));
        assert!(err("at='a'\ncmd=[' ']").contains("empty"));
        assert!(err("at='a'\ncmd=['x']\nlevel=2").contains("no steps"));
        assert!(fill("nope", 1, &mut Rng::with_seed(1)).is_err());
        // Escape codes never reach the terminal.
        let m = fill(
            &format!("{base}at='a'\ncmd=['x']\nout=\"\\u001b[2Jhi\""),
            1,
            &mut Rng::with_seed(1),
        );
        assert_eq!(m.unwrap().steps[0].out, ["[2Jhi"]);
        assert!(build("../x", 1, &mut Rng::with_seed(1)).is_err());
    }

    #[test]
    fn braces() {
        let w = world(&mut Rng::with_seed(1));
        assert_eq!(expand("{{a}} {d1}", &w).unwrap(), format!("{{a}} {}", w["d1"]));
        assert!(expand("}", &w).is_err() && expand("{", &w).is_err());
    }
}
