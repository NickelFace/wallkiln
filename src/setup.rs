// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! setup.rs — `wallkiln setup`: install what `doctor` finds missing.
//!
//! One run, one question. It lists every package it would install and why,
//! what is already here and what no package brings, asks once, installs all
//! of it with one command of apt or pacman, checks again and says what came of it.

#[cfg(target_os = "linux")]
use crate::doctor::{Check, Group};

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Manager {
    Apt,
    Pacman,
}

#[cfg(target_os = "linux")]
impl Manager {
    fn find() -> Option<Manager> {
        use crate::doctor::on_path;
        if on_path("apt-get") && std::path::Path::new("/etc/debian_version").is_file() {
            Some(Manager::Apt)
        } else if on_path("pacman") {
            Some(Manager::Pacman)
        } else {
            None
        }
    }

    fn name(self) -> &'static str {
        match self {
            Manager::Apt => "apt",
            Manager::Pacman => "pacman",
        }
    }

    fn packages(self, check: &Check) -> &'static [&'static str] {
        match self {
            Manager::Apt => check.apt,
            Manager::Pacman => check.pacman,
        }
    }
}

/// A package to install, the group of the most needed check it serves, and what it is for.
#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq)]
struct Package {
    name: &'static str,
    group: Group,
    for_: Vec<&'static str>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Default)]
struct Plan {
    install: Vec<Package>,
    here: Vec<&'static str>,
    /// Missing, but no package brings it: (what, hint).
    by_hand: Vec<(&'static str, &'static str)>,
}

#[cfg(target_os = "linux")]
fn plan(checks: &[Check], manager: Manager, only_required: bool) -> Plan {
    let mut plan = Plan::default();
    for c in checks {
        if c.ok {
            plan.here.push(c.what);
            continue;
        }
        if only_required && c.group != Group::Required {
            continue;
        }
        let names = manager.packages(c);
        if names.is_empty() {
            plan.by_hand.push((c.what, c.hint));
        }
        for &name in names {
            match plan.install.iter_mut().find(|p| p.name == name) {
                Some(p) => p.for_.push(c.what),
                None => plan.install.push(Package { name, group: c.group, for_: vec![c.what] }),
            }
        }
    }
    plan
}

#[cfg(target_os = "linux")]
fn print_plan(plan: &Plan, manager: Manager) {
    if !plan.install.is_empty() {
        println!("Will be installed with {}:", manager.name());
        for group in [Group::Required, Group::Recommended, Group::Programs] {
            let these: Vec<_> = plan.install.iter().filter(|p| p.group == group).collect();
            if these.is_empty() {
                continue;
            }
            println!("  {}", group.title());
            for p in these {
                println!("    {:<44} {}", p.name, p.for_.join("; "));
            }
        }
        println!("  {} also brings what these packages need themselves.", manager.name());
        println!();
    }
    if !plan.here.is_empty() {
        println!("Already here, skipped:");
        for what in &plan.here {
            println!("    {what}");
        }
        println!();
    }
    if !plan.by_hand.is_empty() {
        println!("Missing, but no package brings it:");
        for (what, hint) in &plan.by_hand {
            println!("    {what}");
            println!("      {hint}");
        }
        println!();
    }
}

/// Whether the person said yes.
#[cfg(target_os = "linux")]
fn agreed(count: usize) -> bool {
    use std::io::Write;
    print!("Install {count} package{}? [y/N] ", if count == 1 { "" } else { "s" });
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    if std::io::stdin().read_line(&mut answer).is_err() {
        return false;
    }
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

#[cfg(target_os = "linux")]
fn is_root() -> bool {
    std::process::Command::new("id").arg("-u").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
}

/// The commands that install `names`, as root.
#[cfg(target_os = "linux")]
fn commands(manager: Manager, names: &[&str], root: bool) -> Vec<Vec<String>> {
    let mut lines: Vec<Vec<String>> = match manager {
        Manager::Apt => vec![
            // The lists of packages may be old or, in a fresh system, empty.
            vec!["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "update", "-qq"],
            vec!["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "install", "-y"],
        ],
        Manager::Pacman => vec![vec!["pacman", "-S", "--needed", "--noconfirm"]],
    }
    .into_iter()
    .map(|l| l.into_iter().map(String::from).collect())
    .collect();
    if let Some(last) = lines.last_mut() {
        last.extend(names.iter().map(|n| n.to_string()));
    }
    if !root {
        for line in &mut lines {
            line.insert(0, "sudo".into());
        }
    }
    lines
}

/// `wallkiln setup`; `false` when something WallKiln needs is still missing.
#[cfg(target_os = "linux")]
pub fn run(only_required: bool, dry_run: bool) -> anyhow::Result<bool> {
    println!("WallKiln {} setup", env!("WALLKILN_VERSION"));
    println!();
    let before = crate::doctor::checks();
    let required_ok = |checks: &[Check]| checks.iter().all(|c| c.ok || c.group != Group::Required);
    let Some(manager) = Manager::find() else {
        let plan = plan(&before, Manager::Apt, only_required);
        print_plan(&plan, Manager::Apt);
        println!("Neither apt nor pacman is here: install what is missing with your system's tools.");
        println!("The names above are those of Debian and Ubuntu.");
        return Ok(required_ok(&before));
    };
    let plan = plan(&before, manager, only_required);
    print_plan(&plan, manager);
    if plan.install.is_empty() {
        println!("Everything {} can install is already here.", manager.name());
        return Ok(required_ok(&before));
    }
    if dry_run {
        println!("Nothing was installed (--dry-run).");
        return Ok(required_ok(&before));
    }
    let names: Vec<&str> = plan.install.iter().map(|p| p.name).collect();
    if !agreed(names.len()) {
        println!("Nothing was changed.");
        return Ok(required_ok(&before));
    }
    println!();
    let mut stopped = None;
    for line in commands(manager, &names, is_root()) {
        println!("$ {}", line.join(" "));
        let status = std::process::Command::new(&line[0]).args(&line[1..]).status();
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => {
                stopped = Some(format!("{} stopped with {s}", line.join(" ")));
                break;
            }
            Err(e) => {
                stopped = Some(format!("cannot start {}: {e}", line[0]));
                break;
            }
        }
    }

    // Ask the computer again rather than trust the exit code.
    let after = crate::doctor::checks();
    let now_ok = |what: &str| after.iter().any(|c| c.what == what && c.ok);
    let wanted: Vec<&str> = plan.install.iter().flat_map(|p| p.for_.iter().copied()).collect();
    let mut seen = Vec::new();
    let (mut came, mut failed) = (Vec::new(), Vec::new());
    for what in wanted {
        if seen.contains(&what) {
            continue;
        }
        seen.push(what);
        if now_ok(what) {
            came.push(what)
        } else {
            failed.push(what)
        }
    }
    println!();
    println!("Done.");
    if !came.is_empty() {
        println!("Installed:");
        for p in plan.install.iter().filter(|p| p.for_.iter().all(|w| now_ok(w))) {
            println!("    {}", p.name);
        }
        println!("  Now WallKiln has:");
        for what in &came {
            println!("    ✓ {what}");
        }
    }
    println!("Already here: {} of {} checks.", plan.here.len(), before.len());
    if !failed.is_empty() || stopped.is_some() {
        println!("Did not work out:");
        for what in &failed {
            println!("    ✗ {what}");
        }
        if let Some(why) = &stopped {
            println!("  {why}");
        }
    }
    if !plan.by_hand.is_empty() {
        println!("Still to see to yourself: {}.", plan.by_hand.iter().map(|(w, _)| *w).collect::<Vec<_>>().join("; "));
    }
    Ok(required_ok(&after))
}

#[cfg(windows)]
pub fn run(_only_required: bool, _dry_run: bool) -> anyhow::Result<bool> {
    println!("On Windows the installer brings everything WallKiln needs: run `wallkiln doctor` to check.");
    Ok(true)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn check(ok: bool, what: &'static str, group: Group, apt: &'static [&'static str]) -> Check {
        Check { ok, what, hint: "hint", group, apt, pacman: apt }
    }

    #[test]
    fn a_package_is_listed_once_and_says_what_it_is_for() {
        let checks = [
            check(true, "ffmpeg", Group::Required, &["ffmpeg"]),
            check(false, "pactl", Group::Recommended, &["pulseaudio-utils"]),
            check(false, "parec", Group::Recommended, &["pulseaudio-utils"]),
            check(false, "plasma", Group::Required, &[]),
            check(false, "wine", Group::Programs, &["wine"]),
        ];
        let p = plan(&checks, Manager::Apt, false);
        assert_eq!(p.here, ["ffmpeg"]);
        assert_eq!(p.by_hand, [("plasma", "hint")]);
        assert_eq!(p.install.len(), 2);
        assert_eq!(p.install[0], Package { name: "pulseaudio-utils", group: Group::Recommended, for_: vec!["pactl", "parec"] });
        assert_eq!(p.install[1].name, "wine");

        let only = plan(&checks, Manager::Apt, true);
        assert!(only.install.is_empty());
        assert_eq!(only.by_hand.len(), 1);
    }

    #[test]
    fn it_installs_with_one_command_and_sudo_only_when_needed() {
        let apt = commands(Manager::Apt, &["wine", "xvfb"], false);
        assert_eq!(apt.len(), 2);
        assert!(apt.iter().all(|l| l[0] == "sudo"));
        assert_eq!(apt[1][apt[1].len() - 2..], ["wine", "xvfb"]);
        assert!(apt[1].contains(&"-y".to_string()));
        let pacman = commands(Manager::Pacman, &["wine"], true);
        assert_eq!(pacman, [vec!["pacman", "-S", "--needed", "--noconfirm", "wine"]]);
    }

    #[test]
    fn every_check_names_its_package_for_both_systems_or_none() {
        let checks = crate::doctor::checks();
        for c in &checks {
            assert_eq!(c.apt.is_empty(), c.pacman.is_empty(), "{}", c.what);
        }
        let by_hand: Vec<_> = checks.iter().filter(|c| c.apt.is_empty()).map(|c| c.what).collect();
        assert_eq!(by_hand.len(), 2, "{by_hand:?}");
        assert!(checks.iter().any(|c| c.apt == ["wine"]) && checks.iter().any(|c| c.apt == ["xvfb"]));
    }
}
