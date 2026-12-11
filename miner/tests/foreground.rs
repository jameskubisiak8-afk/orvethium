use anyhow::{ensure, Context, Result};
use orvethium_core::{Block, Chain, Pow};
use serde_json::json;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use tiny_http::{Method, Response, Server};

const ADDRESS: &str = "orvt1d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
const OTHER: &str = "orvt13d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c";

struct Foreground(Option<Child>);

impl Drop for Foreground {
    fn drop(&mut self) {
        if let Some(worker) = &mut self.0 {
            let _ = worker.kill();
            let _ = worker.wait();
        }
    }
}

impl Foreground {
    fn start(server: &Server) -> Result<Self> {
        let child = Command::new(env!("CARGO_BIN_EXE_orvethium-miner"))
            .args([
                "--node",
                &server.server_addr().to_string(),
                "start",
                "--address",
                ADDRESS,
                "--cpu-percent",
                "100",
                "--blocks",
                "1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        Ok(Self(Some(child)))
    }

    fn complete(&mut self) -> Result<Output> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.0.as_mut().unwrap().try_wait()?.is_none() {
            ensure!(Instant::now() < deadline, "miner did not stop");
            std::thread::sleep(Duration::from_millis(25));
        }
        let output = self.0.take().unwrap().wait_with_output()?;
        ensure!(
            output.status.success(),
            "miner failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output)
    }
}

fn listen() -> Server {
    Server::http("127.0.0.1:0").unwrap()
}

#[test]
fn explicit_start_and_resource_limits() {
    let miner = env!("CARGO_BIN_EXE_orvethium-miner");
    let absent = Command::new(miner).output().unwrap();
    assert!(!absent.status.success());
    for (option, value) in [
        ("--cpu-percent", "0"),
        ("--threads", "0"),
        ("--memory-mib", "299"),
    ] {
        let out = Command::new(miner)
            .args(["start", "--address", ADDRESS, option, value])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(!String::from_utf8_lossy(&out.stdout).contains("mining enabled"));
    }
}

#[cfg(unix)]
#[test]
fn ctrl_c_during_template_fetch_stops_before_submission() -> Result<()> {
    let server = listen();
    let mut process = Foreground::start(&server)?;
    let request = server
        .recv_timeout(Duration::from_secs(15))?
        .context("no template request")?;
    let pid = process.0.as_ref().unwrap().id().to_string();
    ensure!(
        Command::new("kill")
            .args(["-INT", &pid])
            .status()?
            .success(),
        "SIGINT failed"
    );
    // The handler can run while the main thread waits for local RPC.
    std::thread::sleep(Duration::from_millis(50));
    let block = Chain::new().template(ADDRESS, 1_704_067_260)?;
    request.respond(Response::from_string(serde_json::to_string(&block)?))?;
    process.complete()?;
    ensure!(
        server.try_recv()?.is_none(),
        "submitted work after stopping"
    );
    Ok(())
}

#[test]
fn stale_candidate_does_not_satisfy_block_limit() -> Result<()> {
    // The local RPC fixture uses real templates and full consensus verification.
    // Two competing blocks arrive before the miner's original job completes.
    let mut chain = Chain::new();
    let start = chain.tip().header.timestamp + 60;
    let stale = chain.template(ADDRESS, start)?;
    let mut pow = Pow::new()?;
    for height in 1..=2 {
        let mut b = chain.template(OTHER, start + 60 * height)?;
        while !pow.check(&b.header)? {
            b.header.nonce += 1;
        }
        chain.add_block(b)?;
    }
    drop(pow);
    let server = listen();
    let mut process = Foreground::start(&server)?;
    let mut got_stale = false;
    let mut got_active = false;
    let deadline = Instant::now() + Duration::from_secs(90);
    while Instant::now() < deadline {
        if process.0.as_mut().unwrap().try_wait()?.is_some() {
            break;
        }
        let Some(mut req) = server.recv_timeout(Duration::from_millis(100))? else {
            continue;
        };
        let path = req.url().to_owned();
        let body = if path == format!("/api/template/{ADDRESS}") {
            let job = if got_stale {
                chain.template(ADDRESS, start + 180)?
            } else {
                stale.clone()
            };
            serde_json::to_value(job)?
        } else if path == "/api/block" && *req.method() == Method::Post {
            let candidate: Block = serde_json::from_reader(req.as_reader())?;
            let id = candidate.id();
            let active = chain.add_block(candidate)?;
            if active {
                got_active = true;
            } else {
                got_stale = true;
            }
            json!({"hash":id,"on_active_chain":active})
        } else {
            anyhow::bail!("unexpected request {path}");
        };
        req.respond(Response::from_string(serde_json::to_string(&body)?))?;
    }
    ensure!(got_stale && got_active, "must submit both candidates");
    let output = process.complete()?;
    let stdout = String::from_utf8(output.stdout)?;
    ensure!(stdout.matches("Stored side-branch block").count() == 1);
    ensure!(stdout.matches("Accepted block").count() == 1);
    Ok(())
}
