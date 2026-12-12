#!/usr/bin/env python3
"""Exercise the packaged native webview using a disposable wallet."""
import argparse
import json
import os
from pathlib import Path
import runpy
import secrets
import shutil
import signal
import socket
import subprocess
import tempfile
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


def smoke(binary, temp, binaries):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = os.environ.copy()
    windows = os.name == "nt"
    if windows:
        # Windows resolves the vault via a known folder outside the temp directory.
        # Only use an empty profile on an ephemeral hosted test machine.
        data = Path(env["APPDATA"]) / "org.orvethium.testnet.wallet"
        if env.get("RUNNER_ENVIRONMENT") != "github-hosted" or (data / "testnet.orvw").exists():
            raise RuntimeError("Windows wallet interaction test needs a clean hosted runner")
        env["WEBVIEW2_USER_DATA_FOLDER"] = str(temp / "webview")
        executable = shutil.which("msedgedriver") or str(Path(env["EdgeWebDriver"]) / "msedgedriver.exe")
        args = [executable, f"--port={port}"]
        caps = {"browserName": "webview2", "ms:edgeOptions": {"binary": str(binary)}}
    else:
        data = temp / "data"
        env.update(TAURI_WEBVIEW_AUTOMATION="true", XDG_DATA_HOME=str(data),
                   XDG_CACHE_HOME=str(temp / "cache"), XDG_CONFIG_HOME=str(temp / "config"))
        args = ["WebKitWebDriver", "--host=127.0.0.1", f"--port={port}"]
        caps = {"webkitgtk:browserOptions": {"binary": str(binary), "args": []}}
    driver = subprocess.Popen(args, env=env, start_new_session=not windows)
    base = f"http://127.0.0.1:{port}"

    def request(path, payload=None, method=None):
        body = None if payload is None else json.dumps(payload).encode()
        req = Request(base + path, data=body, headers={"Content-Type": "application/json"}, method=method)
        try:
            with urlopen(req, timeout=30) as res:
                return json.load(res)["value"]
        except HTTPError as exc:
            raise RuntimeError(f"WebDriver {exc.code}: {exc.read().decode()}") from exc

    node = None
    try:
        deadline = time.monotonic() + 10
        while True:
            try:
                request("/status")
                break
            except URLError:
                if driver.poll() is not None or time.monotonic() > deadline:
                    raise
                time.sleep(0.15)
        session = request("/session", {"capabilities": {"alwaysMatch": caps}})["sessionId"]
        path = f"/session/{session}"

        def js(script, args=None):
            return request(path + "/execute/sync", {"script": script, "args": args or []})

        def wait(script):
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                if js(script):
                    return
                time.sleep(0.2)
            raise AssertionError("Expected view did not appear: " + script + "; visible text: " + js("return document.body.innerText.slice(0,800)"))

        def click(text):
            if not js("const b = [...document.querySelectorAll('button')].find(x=>x.textContent===arguments[0]);"
                      "if (!b || b.disabled) return false; b.click(); return true;", [text]):
                raise AssertionError("Missing control: " + text)

        def password_fields(value):
            fields = request(path + "/elements", {"using": "css selector", "value": "input[type=password]"})
            assert fields
            for field in fields:
                ref = field["element-6066-11e4-a52e-4f735466cecf"]
                request(path + f"/element/{ref}/value", {"text": value})

        phrase = secrets.token_urlsafe(24)
        wait("return document.querySelector('h1')?.textContent === 'Create your wallet'")
        password_fields(phrase)
        click("Create encrypted wallet")
        wait("return document.querySelector('h1')?.textContent === 'Wallet overview'")
        click("Receive")
        wait("return !!document.querySelector('.qr svg')")
        address = js("return document.querySelector('.receive code').textContent")
        assert address.startswith("orvt1") and len(address) == 69
        click("Lock")
        wait("return document.querySelector('h1')?.textContent === 'Unlock your wallet'")
        password_fields(phrase)
        click("Unlock wallet")
        wait("return document.querySelector('h1')?.textContent === 'Wallet overview'")
        click("Receive")
        assert js("return document.querySelector('.receive code').textContent") == address
        if binaries:
            shared = runpy.run_path(str(Path(__file__).resolve().parents[3] / "scripts" / "three-node-test.py"))
            node = shared["Node"](binaries / "orvethium-node", temp, "desktop-node")
            node.start()
            run = shared["run"]
            recipient = run([binaries / "orvethium-wallet", "--password-stdin", "--file", temp / "recipient.orvw",
                             "create"], secrets.token_urlsafe(24) + "\n")

            def mine():
                run([binaries / "orvethium-miner", "--node", node.url.removeprefix("http://"),
                     "start", "--address", address, "--threads", "1", "--blocks", "1"])

            def fill(selector, value):
                field = request(path + "/element", {"using": "css selector", "value": selector})
                ref = field["element-6066-11e4-a52e-4f735466cecf"]
                request(path + f"/element/{ref}/clear", {})
                request(path + f"/element/{ref}/value", {"text": value})

            mine()
            click("Overview")
            js("document.querySelector('details').open=true;")
            fill("details input", node.url)
            click("Connect")
            wait("return document.querySelector('.balance strong')?.textContent === '10 ORVM'")
            click("Send")
            fill(".form label:nth-child(1) input", recipient)
            fill(".form label:nth-child(2) input", "1.25")
            click("Review payment")
            wait("return !!document.querySelector('.review')")
            password_fields(phrase)
            click("Sign and send")
            wait("return document.querySelector('[role=status].notice')?.textContent.startsWith('Submitted transaction ')")
            assert node.api("address/" + recipient)["pending_in_veth"] == 125_000_000
            click("Overview")
            wait("return [...document.querySelectorAll('article small')].some(x=>x.textContent==='Pending')")
            mine()
            click("Connect")
            wait("return [...document.querySelectorAll('article')].some(x=>x.textContent.includes('Sent') && x.textContent.includes('1 confirmation'))")
            assert node.api("address/" + recipient)["available_veth"] == 125_000_000
            print("Desktop fee review, signed payment, pending history, and real confirmation passed.")

        backup = temp / "native-backup.orvw"

        def verified_file(action):
            # Exercise the real IPC command with a fixed fixture path; native OS
            # file pickers are outside the webview and cannot be driven by WebDriver.
            data = request(path + "/execute/async", {
                "script": "const done=arguments[arguments.length-1];"
                          "window.__TAURI_INTERNALS__.invoke('wallet_file',arguments[0])"
                          ".then(address=>done({address}),e=>done({error:String(e)}));",
                "args": [{"action": action, "password": phrase, "backup": str(backup)}]})
            assert data.get("address") == address, data.get("error", "unexpected restored address")

        click("Backup")
        wait("return document.querySelector('h1')?.textContent === 'Back up your wallet'")
        verified_file("backup")
        assert backup.is_file()
        request(path, method="DELETE")

        # Reopen as a fresh installation with only the saved backup.
        vault, = data.rglob("testnet.orvw")
        assert vault.read_bytes() == backup.read_bytes()
        vault.unlink()
        session = request("/session", {"capabilities": {"alwaysMatch": caps}})["sessionId"]
        path = f"/session/{session}"
        wait("return document.querySelector('h1')?.textContent === 'Create your wallet'")
        click("Restore from backup")
        wait("return document.querySelector('h1')?.textContent === 'Restore a wallet'")
        verified_file("restore")
        assert vault.read_bytes() == backup.read_bytes()
        request(path + "/refresh", {})
        wait("return document.querySelector('h1')?.textContent === 'Unlock your wallet'")
        password_fields(phrase)
        click("Unlock wallet")
        wait("return document.querySelector('h1')?.textContent === 'Wallet overview'")
        click("Receive")
        assert js("return document.querySelector('.receive code').textContent") == address
        request(path, method="DELETE")
        print("Desktop encrypted backup and restore passed with a preselected file path.")
        print("Desktop wallet creation, address, QR, lock and unlock passed.")
    finally:
        if node:
            node.stop()
        if driver.poll() is None:
            if windows:
                driver.terminate()
            else:
                os.killpg(driver.pid, signal.SIGTERM)
            try:
                driver.wait(timeout=5)
            except subprocess.TimeoutExpired:
                if windows:
                    driver.kill()
                else:
                    os.killpg(driver.pid, signal.SIGKILL)
                driver.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="desktop executable built with custom-protocol")
    parser.add_argument("--binaries", type=Path, help="also exercise sending with a disposable local node and explicit one-block mining runs")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="orv-wallet-ui-") as temp:
        smoke(args.binary.resolve(strict=True), Path(temp), args.binaries.resolve() if args.binaries else None)
