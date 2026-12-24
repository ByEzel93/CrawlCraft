//! Remembering sign-ins, keys and passwords between runs (Settings › Storage Mode): fills them in
//! at the start, and keeps what the person enters, changes or signs out of.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crawlcraft_engine::in_background;
use crawlcraft_engine::mail::PASSWORD_VARIABLE;
use crawlcraft_engine::vault::{PROXY_PASSWORD, SignIns, Vault};

use crate::Shell;
use crate::i18n::{problem, tr, tr_args};

/// How often changes are looked for.
const OFTEN: Duration = Duration::from_secs(1);
/// How long closing the window waits for them to be written.
const AT_CLOSE: Duration = Duration::from_secs(5);

pub struct Remembered {
    vault: Option<Arc<Vault>>,
    state: State,
    /// Whether it was made sure that nothing is left from a time it was on.
    cleared: bool,
}

enum State {
    Off,
    Reading(Receiver<Result<SignIns, String>>),
    On {
        /// What is kept, for the keys this window has a place for.
        known: SignIns,
        looked: Instant,
    },
    Writing {
        known: SignIns,
        done: Receiver<Result<SignIns, String>>,
    },
    Forgetting(Receiver<Result<(), String>>),
    /// Something went wrong, or another window turned it off.
    Stopped,
}

impl Remembered {
    /// `known`: whether the settings could be read, so that off means off.
    pub fn new(known: bool) -> Remembered {
        Remembered { vault: Vault::own().map(Arc::new), state: State::Off, cleared: !known }
    }
}

/// How long an entered key or password lasts, for the text under its field.
pub fn kept() -> String {
    tr("Kept until CrawlCraft quits, unless sign-ins are remembered (Settings › Storage Mode).")
}

/// [`kept`], and the environment variable that can hold it as well.
pub fn kept_or(variable: &str) -> String {
    format!("{} {}", kept(), tr_args("Scheduled crawls and the command line can also read it from {0}.", &[variable]))
}

/// What this window holds now.
fn mine(shell: &Shell) -> SignIns {
    SignIns::of(&shell.session.config(), &shell.app.smtp_password, &shell.app.proxy_password)
}

/// Fills in what the window has none of.
fn give(shell: &mut Shell, kept: &SignIns) {
    if kept.is_empty() {
        return;
    }
    let mut app = shell.app.clone();
    for app in [&mut app, &mut shell.settings.draft] {
        for (password, name) in [(&mut app.smtp_password, PASSWORD_VARIABLE), (&mut app.proxy_password, PROXY_PASSWORD)] {
            if password.is_empty() {
                *password = kept.key(name).to_string();
            }
        }
    }
    shell.use_app_settings(app, None);
    let mut c = shell.session.config();
    kept.give(&mut c);
    shell.session.set_config(c);
    kept.give(&mut shell.config_draft);
}

fn stop(shell: &mut Shell, why: &str) {
    shell.message = Some((format!("{} {}", tr("The sign-ins aren't remembered:"), problem(why)), true));
    shell.remembered.state = State::Stopped;
}

/// Whether what is remembered is still to come.
pub fn awaited(shell: &Shell) -> bool {
    shell.app.remember_sign_ins && shell.remembered.vault.is_some() && matches!(shell.remembered.state, State::Off | State::Reading(_))
}

/// Starts writing what changed, if anything did.
fn look(shell: &mut Shell, vault: &Arc<Vault>, known: SignIns) {
    let mine = mine(shell);
    shell.remembered.state = if mine == known {
        State::On { known, looked: Instant::now() }
    } else if !known.is_empty() && !vault.exists() {
        // Turned off in another window: writing would bring them back.
        State::Stopped
    } else {
        let (vault, before) = (vault.clone(), known.clone());
        State::Writing { known, done: in_background(move || vault.save(&before, &mine)) }
    };
}

/// Once a frame: reads at the start, writes what changed and forgets all when it is turned off.
pub fn tick(shell: &mut Shell, ctx: &egui::Context) {
    let on = shell.app.remember_sign_ins;
    let Some(vault) = shell.remembered.vault.clone() else { return };
    if !on && matches!(shell.remembered.state, State::Off) {
        // Turning it off may not have come to its end the last time.
        if std::mem::replace(&mut shell.remembered.cleared, true) || !vault.exists() {
            return;
        }
        shell.remembered.state = State::Stopped;
    }
    let closing = ctx.input(|i| i.viewport().close_requested());
    if closing && !on {
        // The window goes right after this frame, and its threads with it. What is being written comes first.
        let done = match std::mem::replace(&mut shell.remembered.state, State::Stopped) {
            State::Forgetting(done) => done,
            before => in_background(move || {
                if let State::Writing { done, .. } = before {
                    let _ = done.recv();
                }
                vault.forget()
            }),
        };
        let _ = done.recv_timeout(AT_CLOSE);
        return;
    }
    match std::mem::replace(&mut shell.remembered.state, State::Stopped) {
        State::Off => shell.remembered.state = State::Reading(in_background(move || vault.read())),
        State::Reading(answer) => match answer.try_recv() {
            Ok(Ok(kept)) => {
                give(shell, &kept);
                let known = kept.among(&mine(shell));
                look(shell, &vault, known);
            }
            Ok(Err(why)) => stop(shell, &why),
            Err(TryRecvError::Empty) => shell.remembered.state = State::Reading(answer),
            Err(TryRecvError::Disconnected) => {}
        },
        State::Writing { known, done } => {
            let got = if closing { done.recv_timeout(AT_CLOSE).ok() } else { done.try_recv().ok() };
            match got {
                Some(Ok(kept)) => {
                    // A provider's server was changed: the key entered for the new one before.
                    give(shell, &kept.beyond(&known));
                    let known = kept.among(&mine(shell));
                    if closing { look(shell, &vault, known) } else { shell.remembered.state = State::On { known, looked: Instant::now() } }
                }
                Some(Err(why)) => stop(shell, &why),
                None => shell.remembered.state = State::Writing { known, done },
            }
        }
        State::On { .. } | State::Stopped if !on => shell.remembered.state = State::Forgetting(in_background(move || vault.forget())),
        State::On { known, looked } if closing || looked.elapsed() >= OFTEN => look(shell, &vault, known),
        State::Forgetting(done) => match done.try_recv() {
            Err(TryRecvError::Empty) => shell.remembered.state = State::Forgetting(done),
            ended => {
                if let Ok(Err(why)) = ended {
                    shell.message = Some((format!("{} {}", tr("The remembered sign-ins couldn't be deleted:"), problem(&why)), true));
                }
                shell.remembered.state = State::Off;
            }
        },
        same => shell.remembered.state = same,
    }
    if closing && let State::Writing { done, .. } = &shell.remembered.state {
        // The window goes right after this frame, and the thread with it.
        let _ = done.recv_timeout(AT_CLOSE);
    }
    match shell.remembered.state {
        State::Off | State::Stopped => {}
        // What was just entered is looked at a little later; without it the window can rest.
        State::On { .. } if ctx.input(|i| i.events.is_empty()) => {}
        State::On { .. } => ctx.request_repaint_after(OFTEN),
        _ => ctx.request_repaint_after(Duration::from_millis(100)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crawlcraft_core::config::Secret;
    use crawlcraft_engine::vault::Keeper;

    use super::*;

    #[derive(Clone, Default)]
    struct Drawer(Arc<Mutex<Option<String>>>);

    impl Keeper for Drawer {
        fn get(&self) -> Result<Option<String>, String> {
            Ok(self.0.lock().expect("drawer").clone())
        }
        fn set(&self, key: &str) -> Result<(), String> {
            *self.0.lock().expect("drawer") = Some(key.into());
            Ok(())
        }
        fn remove(&self) -> Result<(), String> {
            *self.0.lock().expect("drawer") = None;
            Ok(())
        }
    }

    /// Runs frames until `done`, with a second gone by between looks.
    fn until(shell: &mut Shell, done: impl Fn(&Shell) -> bool) {
        let ctx = egui::Context::default();
        for _ in 0..500 {
            if let State::On { looked, .. } = &mut shell.remembered.state {
                *looked = looked.checked_sub(OFTEN).unwrap_or(*looked);
            }
            tick(shell, &ctx);
            if done(shell) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(done(shell), "not done in time: {:?}", shell.message);
    }

    fn enter(shell: &mut Shell, moz: &str) {
        let mut c = shell.session.config();
        c.apis.moz_token = Secret(moz.into());
        shell.session.set_config(c);
    }

    #[test]
    fn a_new_window_has_what_the_last_one_was_given_until_it_is_turned_off() {
        let file = std::env::temp_dir().join(format!("crawlcraft-remembered-{}", std::process::id()));
        let drawer = Drawer::default();
        let vault = Arc::new(Vault::new(file.clone(), Box::new(drawer.clone())));
        let window = || {
            let mut shell = Shell::default();
            shell.app.remember_sign_ins = true;
            shell.remembered.vault = Some(vault.clone());
            shell
        };
        let kept = || vault.read().expect("reads");
        let moz = |s: &Shell| s.session.config().apis.moz_token.0;
        let ready = |s: &Shell| matches!(s.remembered.state, State::On { .. });

        let mut first = window();
        until(&mut first, ready);
        assert!(!file.exists(), "nothing to remember yet");
        enter(&mut first, "a token");
        first.app.smtp_password = "a password".into();
        until(&mut first, |_| !kept().is_empty());

        let mut next = window();
        until(&mut next, ready);
        assert_eq!((moz(&next).as_str(), next.app.smtp_password.as_str()), ("a token", "a password"));
        // Signed out of: gone for the next one too, and the rest stays.
        enter(&mut next, "");
        until(&mut next, |_| kept().key(crawlcraft_engine::moz::KEY_VARIABLE).is_empty());
        until(&mut next, ready);
        assert_eq!((moz(&next).as_str(), kept().key(PASSWORD_VARIABLE)), ("", "a password"));

        next.app.remember_sign_ins = false;
        until(&mut next, |s| matches!(s.remembered.state, State::Off));
        assert_eq!((file.exists(), drawer.0.lock().expect("drawer").clone()), (false, None));
        assert_eq!(next.app.smtp_password, "a password", "this window goes on with it");
        // Another window doesn't bring them back.
        enter(&mut first, "another token");
        until(&mut first, |s| matches!(s.remembered.state, State::Stopped));
        assert!(!file.exists());

        // Closed right after it was turned off, with something still being written.
        let mut last = window();
        until(&mut last, ready);
        enter(&mut last, "a third token");
        until(&mut last, |s| matches!(s.remembered.state, State::Writing { .. }));
        last.app.remember_sign_ins = false;
        let mut close = egui::RawInput::default();
        close.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        egui::Context::default().run_ui(close, |ui| tick(&mut last, ui.ctx())).textures_delta.clear();
        assert_eq!((file.exists(), drawer.0.lock().expect("drawer").clone()), (false, None));

        // What was left all the same goes at the next start.
        let mut c = first.session.config();
        c.apis.moz_token = Secret("left".into());
        vault.save(&SignIns::default(), &SignIns::of(&c, "", "")).expect("saves");
        let mut off = window();
        off.app.remember_sign_ins = false;
        until(&mut off, |s| s.remembered.cleared && matches!(s.remembered.state, State::Off));
        assert_eq!((file.exists(), moz(&off)), (false, String::new()));
    }
}
