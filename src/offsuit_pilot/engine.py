"""Sharingan, the poker model: downloading it, building its server, and asking it what to do.

Everything is pinned: one commit of the code, one Rust version and one set of files, each checked against its SHA-256.
"""

import hashlib
import http.client
import json
import os
import platform
import shutil
import socket
import subprocess
import tarfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

from offsuit_pilot.config import HOME, Problem, load, save

COMMIT = "6a11d9b4e44e4819ed5eacb53552118ed1374f1b"
CODE = f"https://codeload.github.com/markokraemer/poker-sharingan/tar.gz/{COMMIT}"
RUST = "1.101.0"
FILES = "https://huggingface.co/markokraemer/sharingan-1/resolve/main/"
MODEL = "B-local-2e10.plcp"
MODEL_SHA = "cac8885131607607292f82794d870df4cb008a64a36863e0c2f105881151a264"
PARTS = [
    (f"{MODEL}.part-00", "abf7c46f7076ff3ac44fc98564e1a38928932cae1c3b7a0842169a26152763f2"),
    (f"{MODEL}.part-01", "1f6f79cb4e3f787c6966cd8f0d749e3060fa9448f82b7d2bff581c975b9198e4"),
]
TABLES = ("buckets-200.tar", "72c46597e63c6a245037d65989e72e8d03e76078aa758f149a9b2c61694227bc")
SPACE_NEEDED = 34e9  # with the second part twice, while the model is joined
AGENT = {"User-Agent": "offsuit-pilot"}


def model_path() -> Path:
    return Path(load().get("model") or HOME / "models" / MODEL)


def tables_path() -> Path:
    return Path(load().get("tables") or HOME / "models" / "buckets-200")


def server_path() -> Path:
    return HOME / "src" / f"poker-sharingan-{COMMIT}" / "target" / "release" / "sharingan-serve"


def missing() -> list[str]:
    """The parts of the engine that are not installed yet."""
    parts = {"poker model": model_path(), "card tables": tables_path() / "river.u16", "engine": server_path()}
    return [name for name, path in parts.items() if not path.exists()]


# ---------------------------------------------------------------- downloading


def sha256(path: Path, progress=lambda done, total: None) -> str:
    total, done, digest = path.stat().st_size, 0, hashlib.sha256()
    with path.open("rb") as f:
        while block := f.read(1 << 24):
            digest.update(block)
            done += len(block)
            progress(done, total)
    return digest.hexdigest()


def fetch(url: str, to: Path, progress=lambda done, total: None, tries: int = 8) -> None:
    """Downloads a file, going on from where an earlier attempt stopped."""
    to.parent.mkdir(parents=True, exist_ok=True)
    part = to.with_name(to.name + ".download")
    for attempt in range(tries):
        have = part.stat().st_size if part.exists() else 0
        request = urllib.request.Request(url, headers={**AGENT, **({"Range": f"bytes={have}-"} if have else {})})
        try:
            with urllib.request.urlopen(request, timeout=60) as reply:
                if have and reply.status != 206:  # the server sent the whole file again
                    have = 0
                total = have + int(reply.headers.get("Content-Length") or 0)
                with part.open("ab" if have else "wb") as f:
                    while block := reply.read(1 << 20):
                        f.write(block)
                        have += len(block)
                        progress(have, total)
            if have >= total:
                part.rename(to)
                return
        except urllib.error.HTTPError as error:
            if error.code == 416:  # nothing left to download
                part.rename(to)
                return
            if error.code < 500 and error.code != 429:
                raise Problem(f"Could not download {to.name}: the server said {error.code}.") from None
        except (OSError, http.client.HTTPException):
            pass
        time.sleep(min(2**attempt, 30))
    raise Problem(f"The download of {to.name} keeps stopping. Run setup again: it goes on from where it was.")


def checked(url: str, to: Path, digest: str, progress) -> None:
    """Downloads a file and makes sure that it is the right one."""
    if not to.exists():
        fetch(url, to, progress("Downloading " + to.name))
    if sha256(to, progress("Checking " + to.name)) != digest:
        to.unlink()
        raise Problem(f"{to.name} was damaged on the way. Run setup again to download it again.")


def install_model(progress) -> None:
    """The model comes in two parts. The second is appended to the first, so no space is needed for a second copy."""
    folder = HOME / "models"
    target, joined = folder / MODEL, folder / "joined"
    if not target.exists():
        first, second = (folder / name for name, _ in PARTS)
        if not joined.exists():
            for name, digest in PARTS:
                checked(FILES + name, folder / name, digest, progress)
            joined.write_text(str(first.stat().st_size))
        with first.open("r+b") as whole, second.open("rb") as rest:
            whole.truncate(int(joined.read_text()))  # so that an interrupted join can be repeated
            whole.seek(0, 2)
            shutil.copyfileobj(rest, whole, 1 << 24)
        if sha256(first, progress("Checking the whole model")) != MODEL_SHA:
            for path in (first, second, joined):
                path.unlink()
            raise Problem("The model was damaged while joining its parts. Run setup again.")
        first.rename(target)
        second.unlink()
        joined.unlink()
    save(model=None)


def install_tables(progress) -> None:
    folder = HOME / "models"
    if not (folder / "buckets-200" / "river.u16").exists():
        archive = folder / TABLES[0]
        checked(FILES + TABLES[0], archive, TABLES[1], progress)
        with tarfile.open(archive) as tar:
            tar.extractall(folder, filter="data")
        archive.unlink()
    save(tables=None)


def install_server(log: Path) -> None:
    """Builds the server with its own copy of Rust. An existing Rust on this computer is neither used nor changed."""
    if server_path().exists():
        return
    if subprocess.run(["cc", "--version"], capture_output=True).returncode:
        raise Problem("Apple's command line tools are missing. Run: xcode-select --install")
    source = HOME / "src"
    if not server_path().parents[2].exists():
        archive, fresh = source / "code.tar.gz", source / "unpacking"
        fetch(CODE, archive)
        shutil.rmtree(fresh, ignore_errors=True)
        with tarfile.open(archive) as tar:
            tar.extractall(fresh, filter="data")
        (fresh / server_path().parents[2].name).rename(server_path().parents[2])
        archive.unlink()
        shutil.rmtree(fresh)
    env = {**os.environ, "RUSTUP_HOME": str(HOME / "rust" / "rustup"), "CARGO_HOME": str(HOME / "rust" / "cargo")}
    env.pop("RUSTUP_TOOLCHAIN", None)
    cargo = HOME / "rust" / "cargo" / "bin" / "cargo"
    with log.open("a") as out:
        if not cargo.exists():
            chip = "aarch64" if platform.machine() in ("arm64", "aarch64") else "x86_64"
            system = "apple-darwin" if platform.system() == "Darwin" else "unknown-linux-gnu"
            base = f"https://static.rust-lang.org/rustup/dist/{chip}-{system}/rustup-init"
            installer = HOME / "rust" / "rustup-init"
            fetch(base, installer)
            fetch(base + ".sha256", installer.with_suffix(".sha256"))
            if sha256(installer) != installer.with_suffix(".sha256").read_text().split()[0]:
                installer.unlink()
                raise Problem("The Rust installer was damaged on the way. Run setup again.")
            installer.chmod(0o755)
            options = ["-y", "--no-modify-path", "--profile", "minimal", "--default-toolchain", RUST]
            run([str(installer), *options], out, env, HOME)
        # Built so that a failed live search falls back to the trained strategy instead of ending the server.
        command = [str(cargo), f"+{RUST}", "build", "--release", "--locked", "-p", "sharingan-serve"]
        command += ["--config", 'profile.release.panic="unwind"']
        run(command, out, {**env, "RUSTFLAGS": "-C target-cpu=native"}, server_path().parents[2])


def run(command, out, env, folder) -> None:
    if subprocess.run(command, stdout=out, stderr=out, env=env, cwd=folder).returncode:
        raise Problem(f"Building the poker engine failed. The details are in {out.name}")


# ---------------------------------------------------------------- running


class Engine:
    """The model's server, reachable only from this computer, for as long as the game runs."""

    def __init__(self, budget_ms: int = 5000):
        if gone := missing():
            raise Problem(f"Not installed yet: {', '.join(gone)}. Run: offsuit-pilot setup")
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.here = threading.local()
        (HOME / "logs").mkdir(parents=True, exist_ok=True)
        self.log = HOME / "logs" / "engine.log"
        threads = max(2, (os.cpu_count() or 4) - 4)
        command = [server_path(), "--blueprint", model_path(), "--buckets", tables_path(), "--sizing", "local"]
        command += ["--no-auth", "--bind", f"127.0.0.1:{self.port}", "--model-id", "sharingan-1-small"]
        command += ["--search-threads", threads, "--budget-ms", budget_ms]
        self.process = subprocess.Popen([str(c) for c in command], stdout=self.log.open("w"), stderr=subprocess.STDOUT)

    def __enter__(self):
        for _ in range(300):
            if self.process.poll() is not None:
                raise Problem(f"The poker engine stopped at once. The details are in {self.log}")
            try:
                socket.create_connection(("127.0.0.1", self.port), 0.2).close()
                return self
            except OSError:
                time.sleep(0.1)
        self.close()
        raise Problem(f"The poker engine did not start. The details are in {self.log}")

    def __exit__(self, *a):
        self.close()

    def close(self) -> None:
        self.process.terminate()
        try:
            self.process.wait(5)
        except subprocess.TimeoutExpired:
            self.process.kill()

    def decide(self, question: dict) -> dict:
        """Returns {"by", "act", "to", "why", "odds", "ms"}.

        "by" is "table" (the trained strategy), "search" (solved live) or None. None means that the hand left everything
        the model knows, and that the answer comes from the server's own hand-strength rule.
        """
        start = time.perf_counter()
        body, head = json.dumps(question), {"content-type": "application/json"}
        for again in (True, False):
            try:
                link = getattr(self.here, "link", None)
                self.here.link = link = link or http.client.HTTPConnection("127.0.0.1", self.port, timeout=15)
                link.request("POST", "/v1/act", body, head)
                reply = json.loads(link.getresponse().read())
                break
            except (OSError, http.client.HTTPException):
                self.here.link = None
                if not again:
                    raise
        action, odds = reply.get("action") or {}, reply.get("probs") or []
        source = reply.get("source")
        by = "search" if source == "search" else "table" if len(odds) > 1 else None  # the model lists every option
        return {
            "by": by if action else None,
            "act": action.get("type"),
            "to": action.get("to"),
            "why": reply.get("fallback_reason") or (None if by else str(reply.get("error") or "outside what it knows")),
            "odds": {f"{o['type']} {o.get('to') or ''}".strip(): round(o["p"], 2) for o in odds if o["p"] >= 0.01},
            "ms": round((time.perf_counter() - start) * 1000),
        }
