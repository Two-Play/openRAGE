//! `openrage update`: a new version from GitHub.

use std::io::{IsTerminal, Write};

use openrage_app::update::{self, Install, Version};

use crate::*;

pub(crate) fn cmd_update(cfg: &Config, check_only: bool, pre: bool) -> Result<()> {
    update::clean_up();
    let prereleases = pre || cfg.update_prereleases.unwrap_or(false);
    let current = Version::current();
    let Some(release) = update::check(prereleases, true)? else {
        outln!("OpenRAGE {current} is the newest version.");
        return Ok(());
    };
    outln!("OpenRAGE {} is available (this is {current}): {}", release.version, release.page);
    if check_only {
        return Ok(());
    }
    let install = Install::detect();
    if let Err(why) = update::installable(&release, &install) {
        outln!("{why}");
        return Ok(());
    }
    let tty = std::io::stderr().is_terminal();
    let mut shown = u64::MAX;
    update::install(&release, &install, &mut |done, total| {
        let percent = done * 100 / total.max(1);
        if tty && percent != shown {
            shown = percent;
            eprint!("\rDownloading… {percent} %");
            let _ = std::io::stderr().flush();
        }
    })?;
    if tty {
        eprintln!();
    }
    outln!("Installed OpenRAGE {}; it runs from the next start.", release.version);
    Ok(())
}
