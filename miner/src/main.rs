//! Foreground-only CPU miner. Workers exist only for the duration of "start".
use anyhow::{bail, ensure, Context, Result};
use clap::{Parser, Subcommand};
use orvethium_core::{validate_address, Block, Pow, COIN};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    net::SocketAddr,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Parser)]
#[command(about = "Orvethium experimental testnet CPU miner")]
struct Cli {
    #[arg(long, default_value = "127.0.0.1:18731", global = true)]
    node: SocketAddr,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Explicitly start foreground mining. Press Ctrl+C to stop.
    Start {
        #[arg(long)]
        address: String,
        #[arg(long, default_value_t = 1, value_parser=clap::value_parser!(u16).range(1..=32))]
        threads: u16,
        /// Approximate active CPU percentage per worker.
        #[arg(long, default_value_t = 50, value_parser=clap::value_parser!(u8).range(1..=100))]
        cpu_percent: u8,
        /// Memory budget for worker caches and execution scratchpads.
        #[arg(long, default_value_t = 512)]
        memory_mib: u64,
        /// Pause work above this CPU temperature. Requires a supported sensor.
        #[arg(long, value_parser=clap::value_parser!(u8).range(1..=110))]
        max_temp: Option<u8>,
        /// Stop after this many submissions observed on the node's active chain.
        #[arg(long, value_parser=clap::value_parser!(u64).range(1..))]
        blocks: Option<u64>,
        /// Stop when a supervising application's input pipe closes.
        #[arg(long)]
        stop_on_stdin_close: bool,
    },
    /// Show confirmed coinbase payments to this address on the selected chain.
    History {
        #[arg(long)]
        address: String,
    },
}

type SharedJob = Arc<RwLock<(u64, Option<Arc<Block>>)>>;
enum Event {
    Found(u64, Block),
    Failed(String),
}

fn temperature() -> Option<f64> {
    let mut hottest: Option<i64> = None;
    for device in fs::read_dir("/sys/class/hwmon").ok()?.flatten() {
        let path = device.path();
        let name = fs::read_to_string(path.join("name")).unwrap_or_default();
        if !matches!(
            name.trim(),
            "coretemp" | "k10temp" | "zenpower" | "cpu_thermal"
        ) {
            continue;
        }
        for sensor in fs::read_dir(path).into_iter().flatten().flatten() {
            let file = sensor.file_name();
            let file = file.to_string_lossy();
            if file.starts_with("temp") && file.ends_with("_input") {
                if let Some(value) = fs::read_to_string(sensor.path())
                    .ok()
                    .and_then(|v| v.trim().parse::<i64>().ok())
                {
                    if (0..=150_000).contains(&value) {
                        hottest = Some(hottest.unwrap_or(value).max(value));
                    }
                }
            }
        }
    }
    hottest.map(|n| n as f64 / 1000.0)
}

fn thermal_pause(observed: Option<f64>, limit: u8) -> Result<bool> {
    Ok(observed.context("CPU temperature sensor unavailable")? >= f64::from(limit))
}

fn idle_time(active: Duration, percent: u8) -> Duration {
    active.mul_f64(f64::from(100 - percent) / f64::from(percent))
}

struct Workers {
    running: Arc<AtomicBool>,
    hot: Arc<AtomicBool>,
    hashes: Arc<AtomicU64>,
    job: SharedJob,
    events: mpsc::Sender<Event>,
}

impl Workers {
    fn monitor_temperature(&self, limit: u8) {
        while self.running.load(Ordering::Acquire) {
            match thermal_pause(temperature(), limit) {
                Ok(hot) => self.hot.store(hot, Ordering::Release),
                Err(e) => {
                    self.hot.store(true, Ordering::Release);
                    let _ = self.events.send(Event::Failed(e.to_string()));
                    return;
                }
            }
            for _ in 0..10 {
                if !self.running.load(Ordering::Acquire) {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn work(&self, index: u16, count: u16, cpu_percent: u8) -> Result<()> {
        let mut pow = Pow::new()?;
        let mut generation = 0;
        let mut current = None;
        while self.running.load(Ordering::Acquire) {
            {
                let job = self.job.read().expect("job lock");
                if job.0 != generation {
                    generation = job.0;
                    current = job.1.as_deref().cloned();
                    if let Some(block) = &mut current {
                        block.header.nonce = u64::from(index);
                    }
                }
            }
            if self.hot.load(Ordering::Relaxed) || current.is_none() {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            let block = current.as_mut().expect("current job");
            let start = Instant::now();
            let valid = pow.check(&block.header)?;
            self.hashes.fetch_add(1, Ordering::Relaxed);
            if valid {
                self.events
                    .send(Event::Found(generation, current.take().unwrap()))?;
            } else {
                block.header.nonce = block
                    .header
                    .nonce
                    .checked_add(u64::from(count))
                    .context("nonce space exhausted")?;
            }
            let sleep = idle_time(start.elapsed(), cpu_percent);
            let until = Instant::now() + sleep;
            while self.running.load(Ordering::Relaxed) && Instant::now() < until {
                thread::sleep(
                    (until.saturating_duration_since(Instant::now()))
                        .min(Duration::from_millis(50)),
                );
            }
        }
        Ok(())
    }
}

struct Session<'a> {
    api: &'a str,
    http: &'a ureq::Agent,
    address: &'a str,
    limit: Option<u64>,
}

impl Session<'_> {
    fn mine(&self, workers: &Workers, rx: mpsc::Receiver<Event>) -> Result<()> {
        let mut generation = 0;
        let mut next_refresh = Instant::now();
        let mut last_stats = Instant::now();
        let mut last_count = 0;
        let mut accepted = 0;
        let mut last_job = None;
        let mut difficulty = 0;
        let mut temp = None;
        while workers.running.load(Ordering::Acquire) {
            if Instant::now() >= next_refresh {
                temp = temperature();
                let block: Block = self
                    .http
                    .get(&format!("{}/template/{}", self.api, self.address))
                    .call()?
                    .into_json()?;
                ensure!(
                    block.miner == self.address && block.header.merkle_root == block.merkle_root(),
                    "node template has an incorrect recipient or Merkle root"
                );
                let job_id = (
                    block.header.previous.clone(),
                    block.header.merkle_root.clone(),
                );
                difficulty = block.header.difficulty;
                if last_job.as_ref() != Some(&job_id) {
                    generation += 1;
                    *workers.job.write().expect("job lock") = (generation, Some(Arc::new(block)));
                    last_job = Some(job_id);
                }
                next_refresh = Instant::now() + Duration::from_secs(2);
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Event::Found(id, block))
                    if id == generation && workers.running.load(Ordering::Acquire) =>
                {
                    let response = self
                        .http
                        .post(&format!("{}/block", self.api))
                        .send_json(&block);
                    match response {
                        Ok(r) => {
                            let data: Value = r.into_json()?;
                            ensure!(
                                data["hash"].as_str() == Some(&block.id()),
                                "node returned unexpected block ID"
                            );
                            // Valid side-branch blocks are also stored by the node.
                            // Count a reward only when the node selects the block.
                            if data["on_active_chain"]
                                .as_bool()
                                .context("node omitted active-chain status")?
                            {
                                accepted += 1;
                                println!(
                                    "Accepted block {} at height {} ({} Veth)",
                                    block.id(),
                                    block.header.height,
                                    block.reward
                                );
                                if self.limit == Some(accepted) {
                                    break;
                                }
                            } else {
                                println!(
                                    "Stored side-branch block {} at height {}",
                                    block.id(),
                                    block.header.height
                                );
                            }
                        }
                        Err(ureq::Error::Status(400 | 409 | 422, _)) => {
                            eprintln!("Node declined candidate; refreshing template")
                        }
                        Err(e) => return Err(e.into()),
                    }
                    // Discard simultaneous hits on the old template.
                    generation += 1;
                    *workers.job.write().expect("job lock") = (generation, None);
                    last_job = None;
                    next_refresh = Instant::now();
                }
                Ok(Event::Failed(e)) => bail!("worker stopped: {e}"),
                _ => {}
            }
            if last_stats.elapsed() >= Duration::from_secs(2) {
                let count = workers.hashes.load(Ordering::Relaxed);
                let rate = (count - last_count) as f64 / last_stats.elapsed().as_secs_f64();
                let temperature = temp.map_or("unavailable".into(), |t| format!("{t:.1} °C"));
                let state = if workers.hot.load(Ordering::Relaxed) {
                    "cooling"
                } else {
                    "mining"
                };
                println!("{state} | {rate:.2} H/s | difficulty {difficulty} | {accepted} accepted | CPU {temperature}");
                last_count = count;
                last_stats = Instant::now();
            }
        }
        Ok(())
    }
}

fn print_history(data: &Value, out: &mut impl Write) -> Result<()> {
    let mut found = false;
    for tx in data["transactions"]
        .as_array()
        .context("invalid history response")?
    {
        if tx["kind"] == "coinbase" {
            let amount = tx["amount_veth"].as_u64().context("invalid reward")?;
            let height = tx["height"].as_u64().context("invalid height")?;
            let confirmations = tx["confirmations"]
                .as_u64()
                .context("invalid confirmations")?;
            let id = tx["txid"].as_str().context("invalid coinbase ID")?;
            writeln!(
                out,
                "{height}  {}.{:08} ORVM  {confirmations} confirmations  {id}",
                amount / COIN,
                amount % COIN
            )?;
            found = true;
        }
    }
    if !found {
        writeln!(out, "No confirmed mining rewards for this address.")?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    ensure!(
        cli.node.ip().is_loopback(),
        "use the local node RPC endpoint"
    );
    let api = format!("http://{}/api", cli.node);
    let http = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(20))
        .build();
    match cli.command {
        Command::History { address } => {
            ensure!(validate_address(&address), "invalid testnet address");
            let data: Value = http
                .get(&format!("{api}/address/{address}"))
                .call()?
                .into_json()?;
            print_history(&data, &mut std::io::stdout().lock())?;
        }
        Command::Start {
            address,
            threads,
            cpu_percent,
            memory_mib,
            max_temp,
            blocks,
            stop_on_stdin_close,
        } => {
            ensure!(validate_address(&address), "invalid testnet address");
            ensure!(
                u64::from(threads) * 300 <= memory_mib,
                "allow 300 MiB of worker memory per thread"
            );
            ensure!(
                usize::from(threads) <= thread::available_parallelism()?.get(),
                "thread count exceeds available CPUs"
            );
            let paused = max_temp
                .map(|limit| thermal_pause(temperature(), limit))
                .transpose()?
                .unwrap_or(false);
            let (events, rx) = mpsc::channel();
            let workers = Arc::new(Workers {
                running: Arc::new(AtomicBool::new(true)),
                hot: Arc::new(AtomicBool::new(paused)),
                hashes: Arc::new(AtomicU64::new(0)),
                job: Arc::new(RwLock::new((0, None))),
                events,
            });
            if stop_on_stdin_close {
                let running = Arc::clone(&workers.running);
                thread::spawn(move || {
                    let mut buffer = [0; 64];
                    let mut stdin = std::io::stdin().lock();
                    while matches!(stdin.read(&mut buffer), Ok(n) if n > 0) {}
                    running.store(false, Ordering::Release);
                });
            }
            let stop = Arc::clone(&workers.running);
            ctrlc::set_handler(move || stop.store(false, Ordering::Release))?;
            println!("Foreground testnet mining enabled for {address}. {threads} worker(s), {cpu_percent}% CPU per worker. Ctrl+C to stop.");
            thread::scope(|scope| {
                if let Some(limit) = max_temp {
                    let w = Arc::clone(&workers);
                    scope.spawn(move || w.monitor_temperature(limit));
                }
                for index in 0..threads {
                    let w = Arc::clone(&workers);
                    scope.spawn(move || {
                        if let Err(e) = w.work(index, threads, cpu_percent) {
                            let _ = w.events.send(Event::Failed(e.to_string()));
                        }
                    });
                }
                let result = Session {
                    api: &api,
                    http: &http,
                    address: &address,
                    limit: blocks,
                }
                .mine(&workers, rx);
                workers.running.store(false, Ordering::Release);
                result
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cpu_duty_cycle_and_thermal_boundary() {
        let active = Duration::from_millis(10);
        assert_eq!(idle_time(active, 25), Duration::from_millis(30));
        assert_eq!(idle_time(active, 100), Duration::ZERO);
        assert_eq!(idle_time(active, 1), Duration::from_millis(990));
        assert!(thermal_pause(None, 70).is_err());
        assert!(thermal_pause(Some(70.0), 70).unwrap());
        assert!(!thermal_pause(Some(69.9), 70).unwrap());
    }

    #[test]
    fn history_shows_only_rewards_and_preserves_veth() {
        let sample = json!({"transactions":[
            {"kind":"transfer","amount_veth":4000},
            {"kind":"coinbase","height":8,"confirmations":2,"amount_veth":1_000_000_001u64,"txid":"abc"}
        ]});
        let mut out = Vec::new();
        print_history(&sample, &mut out).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "8  10.00000001 ORVM  2 confirmations  abc\n"
        );
        let mut empty = Vec::new();
        print_history(&json!({"transactions":[]}), &mut empty).unwrap();
        assert!(String::from_utf8(empty)
            .unwrap()
            .starts_with("No confirmed"));
    }
}
