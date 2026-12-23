//! The daemon: runs on both computers and keeps the mouse with the keyboard.

#![windows_subsystem = "windows"]

mod tray;

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::bail;
use les::config::{self, Config, Device};
use les::follow::{Action, Eviction, Follow};
use les::mover::Mover;
use les::status::Status;
use les::{battery, hidpp, net, notify, permission, presence};

const POLL: Duration = Duration::from_millis(100);
const BIND_RETRY: Duration = Duration::from_secs(5);
/// A running process does not notice the permission being granted, so without
/// it we exit after this long and launchd starts us again.
const PERMISSION_RETRY: Duration = Duration::from_secs(5);
/// A mouse that has just connected needs a moment before it answers.
const APPLY_AFTER: Duration = Duration::from_millis(300);
const APPLY_RETRY: Duration = Duration::from_secs(2);
const APPLY_ATTEMPTS: u32 = 5;
const MAX_LOG: u64 = 1 << 20;

fn main() {
    let log = Log::open().expect("cannot open the log file");
    // Without this, a panic would end one thread and leave a daemon that does
    // only half its work.
    std::panic::set_hook(Box::new({
        let log = log.clone();
        move |panic| {
            log.line(format!("{panic}"));
            std::process::exit(101);
        }
    }));
    if let Err(error) = run(log.clone()) {
        log.line(format!("fatal: {error:#}"));
        std::process::exit(1);
    }
}

fn run(log: Log) -> anyhow::Result<()> {
    let config = config::load()?;
    if !permission::granted() {
        sleep(PERMISSION_RETRY);
        bail!("allow lesd in System Settings > Privacy & Security > Input Monitoring");
    }
    log.line(format!(
        "started {} on channel {}",
        env!("CARGO_PKG_VERSION"),
        config.channel
    ));
    let shared = Arc::new(Shared {
        state: Mutex::new(State {
            config,
            config_changed: false,
            follow: Follow::new(Instant::now()),
            moves: VecDeque::new(),
            status: Status::default(),
        }),
        log,
    });

    std::thread::spawn({
        let shared = shared.clone();
        move || {
            // Tailscale may come up after us.
            loop {
                if let Err(error) = net::serve(&config, |line| shared.answer(line)) {
                    shared
                        .log
                        .line(format!("listen on {}: {error}", config.listen));
                }
                sleep(BIND_RETRY);
            }
        }
    });

    std::thread::spawn({
        let shared = shared.clone();
        move || {
            let mut devices = Devices::new(shared).unwrap();
            loop {
                devices.tick();
                sleep(POLL);
            }
        }
    });

    // Both systems want icons on the main thread.
    tray::run(&shared)
}

/// What the network thread and the device loop both use.
struct Shared {
    state: Mutex<State>,
    log: Log,
}

struct State {
    config: Config,
    config_changed: bool,
    follow: Follow,
    /// Moves requested by the `les` command line tool.
    moves: VecDeque<(&'static str, Device, u8)>,
    status: Status,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn warn(&self, title: &str, text: &str) {
        let result = notify::show(title, text);
        self.log
            .line(format!("notification: {title}, {text}: {result:?}"));
    }

    /// Answers a request. Never waits for a device, so that the other computer
    /// is not kept waiting.
    fn answer(&self, line: &str) -> String {
        let words: Vec<&str> = line.split(' ').collect();
        match words[..] {
            ["claim"] => {
                self.state().follow.claimed_by_peer(Instant::now());
                "ok".into()
            }
            ["wanted"] => if self.state().follow.wants_mouse() {
                "yes"
            } else {
                "no"
            }
            .into(),
            ["status"] => serde_json::to_string(&self.state().status).unwrap(),
            ["reload"] => match config::load() {
                Ok(config) => {
                    let mut state = self.state();
                    state.config = config;
                    state.config_changed = true;
                    "ok".into()
                }
                Err(error) => error.to_string().replace('\n', " "),
            },
            ["notify"] => {
                self.warn(
                    "Easy Switch",
                    "This is what a low battery warning looks like",
                );
                "ok".into()
            }
            ["move", name, channel] => {
                let mut state = self.state();
                let (name, device) = match name {
                    "keyboard" => ("keyboard", state.config.keyboard),
                    "mouse" => ("mouse", state.config.mouse),
                    _ => return "unknown device".into(),
                };
                match channel.parse() {
                    Ok(channel @ 1..=3) => {
                        state.moves.push_back((name, device, channel));
                        "ok".into()
                    }
                    _ => "bad channel".into(),
                }
            }
            _ => "unknown request".into(),
        }
    }
}

/// The only part that talks to the devices.
struct Devices {
    shared: Arc<Shared>,
    mover: Mover,
    /// Whether the keyboard and the mouse were connected last time.
    seen: Option<(bool, bool)>,
    keyboard_battery: battery::Monitor,
    mouse_battery: battery::Monitor,
    /// When to set the mouse up, and how many attempts are left.
    apply: Option<(Instant, u32)>,
}

impl Devices {
    fn new(shared: Arc<Shared>) -> hidpp::Result<Self> {
        let now = Instant::now();
        Ok(Self {
            shared,
            mover: Mover::new()?,
            seen: None,
            keyboard_battery: battery::Monitor::new(now),
            mouse_battery: battery::Monitor::new(now),
            apply: None,
        })
    }

    fn tick(&mut self) {
        let shared = self.shared.clone();
        let (config, config_changed) = {
            let mut state = shared.state();
            (state.config, std::mem::take(&mut state.config_changed))
        };
        let connected = |d: Device| presence::is_connected(d.vendor, d.product);
        let (keyboard, mouse) = (connected(config.keyboard), connected(config.mouse));
        let now = Instant::now();

        let before = self.seen.replace((keyboard, mouse));
        if before != Some((keyboard, mouse)) {
            shared.log.line(format!(
                "keyboard {}, mouse {}",
                here(keyboard),
                here(mouse)
            ));
            self.keyboard_battery.switched(now);
            self.mouse_battery.switched(now);
        }
        let mouse_arrived = mouse && !before.is_some_and(|(_, mouse)| mouse);
        if mouse_arrived {
            self.apply = Some((now + APPLY_AFTER, APPLY_ATTEMPTS));
        } else if config_changed {
            self.apply = Some((now, APPLY_ATTEMPTS));
        }

        let (action, requested) = {
            let mut state = shared.state();
            state.status.keyboard.connected = keyboard;
            state.status.mouse.connected = mouse;
            let action = state.follow.observe(now, keyboard, mouse);
            (action.filter(|_| config.follow), state.moves.pop_front())
        };
        if let Some((name, device, channel)) = requested {
            let result = self.mover.send(device, channel);
            shared
                .log
                .line(format!("requested: {name} to {channel}: {result:?}"));
        }
        match action {
            Some(Action::Claim) => {
                let reply = net::request(config.peer, "claim");
                shared.log.line(format!("claim mouse: {reply:?}"));
                let accepted = reply.is_ok_and(|r| r == "ok");
                shared.state().follow.claim_done(Instant::now(), accepted);
            }
            Some(Action::Evict) => {
                let result = self.evict(&config);
                shared.state().follow.evict_done(Instant::now(), result);
            }
            // Everything else can wait until the mouse is where it belongs.
            None => {
                if mouse {
                    self.apply_settings(&config);
                    self.check_battery("Mouse", &config);
                }
                if keyboard {
                    self.check_battery("Keyboard", &config);
                }
            }
        }
    }

    fn evict(&mut self, config: &Config) -> Eviction {
        let log = &self.shared.log;
        match net::request(config.peer, "wanted").as_deref() {
            Ok("yes") => {
                let result = self.mover.send(config.mouse, config.peer_channel);
                log.line(format!("move mouse to {}: {result:?}", config.peer_channel));
                if result.is_ok() {
                    Eviction::Sent
                } else {
                    Eviction::Failed
                }
            }
            Ok(_) => Eviction::NotWanted,
            Err(error) => {
                log.line(format!("keeping the mouse, peer unreachable: {error}"));
                Eviction::Failed
            }
        }
    }

    fn apply_settings(&mut self, config: &Config) {
        let Some((at, attempts)) = self.apply else {
            return;
        };
        if Instant::now() < at {
            return;
        }
        self.apply = None;
        match self.mover.apply(config) {
            Ok(settings) => {
                let before = self.shared.state().status.mouse_settings.replace(settings);
                if before != Some(settings) {
                    self.shared.log.line(format!("mouse: {settings:?}"));
                }
            }
            Err(error) => {
                self.shared.log.line(format!("mouse settings: {error}"));
                if attempts > 1 {
                    self.apply = Some((Instant::now() + APPLY_RETRY, attempts - 1));
                }
            }
        }
    }

    fn check_battery(&mut self, name: &str, config: &Config) {
        let (monitor, device) = match name {
            "Mouse" => (&mut self.mouse_battery, config.mouse),
            _ => (&mut self.keyboard_battery, config.keyboard),
        };
        if !monitor.due(Instant::now()) {
            return;
        }
        let reading = self.mover.battery(device);
        let low = monitor.record(Instant::now(), &reading, config.low_battery);
        self.shared.log.line(format!("{name} battery: {reading:?}"));
        if let Ok(battery) = reading {
            let status = &mut self.shared.state().status;
            match name {
                "Mouse" => status.mouse.battery = Some(battery),
                _ => status.keyboard.battery = Some(battery),
            }
        }
        if let Some(percent) = low {
            self.shared.warn(
                &format!("{name} battery is low"),
                &format!("{percent}% left"),
            );
        }
    }
}

fn here(connected: bool) -> &'static str {
    if connected { "here" } else { "away" }
}

#[derive(Clone)]
struct Log(Arc<Mutex<File>>);

impl Log {
    fn open() -> std::io::Result<Self> {
        let path = config::dir().join("lesd.log");
        std::fs::create_dir_all(config::dir())?;
        let full = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_LOG);
        let mut options = OpenOptions::new();
        options.create(true).write(true);
        if full {
            options.truncate(true)
        } else {
            options.append(true)
        };
        Ok(Self(Arc::new(Mutex::new(options.open(path)?))))
    }

    fn line(&self, text: impl std::fmt::Display) {
        let now = jiff::ZonedDateTime::now()
            .strftime("%Y-%m-%d %H:%M:%S%.3f")
            .to_string();
        let _ = writeln!(self.0.lock().unwrap(), "{now} {text}");
    }
}
