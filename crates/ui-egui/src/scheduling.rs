//! Scheduled tasks in the window (File › Scheduling).

use crawlcraft_engine::Command;
use crawlcraft_engine::schedule::{ListSource, Mode, Task};

use crate::Shell;
use crate::i18n::{problem, tr_args};

/// Starts a scheduled task that crawls in the window: its configuration, its APIs and its seed.
pub fn start(shell: &mut Shell, task: &Task) {
    let config = match task.config.as_str() {
        "" => Ok(crawlcraft_core::CrawlConfig::default()),
        file => std::fs::read_to_string(file).map_err(|e| format!("Couldn't read {file}: {e}")).and_then(|t| crawlcraft_core::CrawlConfig::from_json(&t)),
    };
    let mut c = match config {
        Ok(c) => c,
        Err(why) => return shell.message = Some((problem(&why), true)),
    };
    for api in &task.apis {
        api.switch_on(&mut c);
    }
    shell.run(Command::SetConfig(Box::new(c)));
    let seed = task.seed.trim().to_string();
    match (task.mode, task.source) {
        (Mode::Spider, _) => {
            shell.url_input = seed.clone();
            shell.run(Command::Start(seed));
        }
        (Mode::List, source) => {
            crate::list_mode::set_mode(shell, crawlcraft_engine::CrawlMode::List);
            match source {
                ListSource::Sitemap => shell.run(Command::StartSitemapList(seed)),
                ListSource::File => match std::fs::read_to_string(&seed) {
                    Ok(text) => crate::list_mode::crawl_text(shell, text),
                    Err(e) => shell.message = Some((tr_args("Couldn't read {0}: {1}", &[&seed, &e.to_string()]), true)),
                },
            }
        }
    }
}
