//! Command line companion to the `lesd` daemon.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use les::config::{self, Config};
use les::mover::Mover;
use les::net;
use les::status::{self, DeviceStatus};

const USAGE: &str = "\
les status                            what is connected where
les devices                           talk to the devices connected here
les move <keyboard|mouse> <1|2|3>     move one device
les notify                            show a test notification on both computers
les bench mouse [rounds] [pause s]    move the mouse back and forth
les bench follow [rounds] [pause s]   move the keyboard and time the mouse following it";

const BENCH_POLL: Duration = Duration::from_millis(20);
const RESEND: Duration = Duration::from_millis(1500);
const GIVE_UP: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<()> {
    let number = |i: usize, default: u32| match args.get(i) {
        Some(text) => text
            .parse()
            .with_context(|| format!("not a number: {text}")),
        None => Ok(default),
    };
    match args {
        ["status"] => status(&config::load()?),
        ["notify"] => {
            let config = config::load()?;
            for (name, at) in [("here", config.listen), ("peer", config.peer)] {
                println!(
                    "{name}: {}",
                    request(at, "notify").unwrap_or_else(|e| format!("{e:#}"))
                );
            }
            Ok(())
        }
        ["devices"] => devices(&config::load()?),
        [
            "move",
            device @ ("keyboard" | "mouse"),
            channel @ ("1" | "2" | "3"),
        ] => {
            let config = config::load()?;
            let from = find(&config, device)?
                .with_context(|| format!("the {device} is not connected anywhere"))?;
            request(from, &format!("move {device} {channel}")).map(drop)
        }
        ["bench", what @ ("mouse" | "follow"), ..] if args.len() <= 4 => bench(
            &config::load()?,
            *what == "follow",
            number(2, 10)?,
            number(3, 3)?,
        ),
        _ => bail!(USAGE),
    }
}

fn request(to: SocketAddr, line: &str) -> Result<String> {
    net::request(to, line).with_context(|| to.to_string())
}

fn has(at: SocketAddr, device: &str) -> Result<bool> {
    let status = status::fetch(at).with_context(|| at.to_string())?;
    Ok(match device {
        "keyboard" => status.keyboard.connected,
        _ => status.mouse.connected,
    })
}

fn find(config: &Config, device: &str) -> Result<Option<SocketAddr>> {
    for at in [config.listen, config.peer] {
        if has(at, device)? {
            return Ok(Some(at));
        }
    }
    Ok(None)
}

fn status(config: &Config) -> Result<()> {
    let show = |device: DeviceStatus| if device.connected { "here" } else { "away" };
    for (name, at) in [("here", config.listen), ("peer", config.peer)] {
        match status::fetch(at) {
            Ok(s) => println!(
                "{name}: keyboard {}, mouse {}",
                show(s.keyboard),
                show(s.mouse)
            ),
            Err(error) => println!("{name}: lesd {error}"),
        }
    }
    Ok(())
}

fn devices(config: &Config) -> Result<()> {
    let mut mover = Mover::new()?;
    for (name, device) in [("keyboard", config.keyboard), ("mouse", config.mouse)] {
        println!(
            "{name}: {}",
            mover.describe(device).unwrap_or_else(|e| e.to_string())
        );
    }
    Ok(())
}

/// Moves the mouse, or the keyboard with the mouse expected to follow, between
/// the computers. Times are from the command to the device being connected.
fn bench(config: &Config, follow: bool, rounds: u32, pause: u32) -> Result<()> {
    let moved = if follow { "keyboard" } else { "mouse" };
    let (mut failed, mut resent) = (0, 0);
    let (mut arrivals, mut lags) = (Vec::new(), Vec::new());

    for round in 1..=rounds {
        let from = wait_for(config, moved)?;
        let (to, channel) = if from == config.listen {
            (config.peer, config.peer_channel)
        } else {
            (config.listen, config.channel)
        };
        let command = format!("move {moved} {channel}");
        let start = Instant::now();
        let mut sent = start;
        request(from, &command)?;

        let (mut arrived, mut followed) = (None, None);
        while start.elapsed() < GIVE_UP && (arrived.is_none() || followed.is_none()) {
            sleep(BENCH_POLL);
            if arrived.is_none() && has(to, moved).unwrap_or(false) {
                arrived = Some(start.elapsed());
            }
            if arrived.is_some() && has(to, "mouse").unwrap_or(false) {
                followed = Some(start.elapsed());
            }
            if arrived.is_none() && sent.elapsed() > RESEND && has(from, moved).unwrap_or(false) {
                request(from, &command)?;
                sent = Instant::now();
                resent += 1;
            }
        }
        let show = |time: Option<Duration>| {
            time.map_or("never".into(), |t| format!("{} ms", t.as_millis()))
        };
        if follow {
            println!(
                "{round:>3} to {channel}: keyboard {}, mouse {}",
                show(arrived),
                show(followed)
            );
        } else {
            println!("{round:>3} to {channel}: {}", show(arrived));
        }
        match (arrived, followed) {
            (Some(a), Some(f)) => {
                arrivals.push(a);
                lags.push(f - a);
            }
            _ => failed += 1,
        }
        sleep(Duration::from_secs(pause.into()));
    }

    println!(
        "\n{} of {rounds} ok, {resent} commands repeated",
        rounds - failed
    );
    summary(moved, &mut arrivals);
    if follow {
        summary("mouse after keyboard", &mut lags);
    }
    Ok(())
}

fn wait_for(config: &Config, device: &str) -> Result<SocketAddr> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if let Some(at) = find(config, device)? {
            return Ok(at);
        }
        sleep(BENCH_POLL);
    }
    bail!("the {device} did not come back to either computer")
}

fn summary(name: &str, times: &mut [Duration]) {
    times.sort();
    if let [min, .., max] = times {
        let (min, max) = (min.as_millis(), max.as_millis());
        println!(
            "{name}: min {min}, median {}, max {max} ms",
            times[times.len() / 2].as_millis()
        );
    }
}
