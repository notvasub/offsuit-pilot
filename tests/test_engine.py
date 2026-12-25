"""The installer against a small local web server that drops connections, and the join of the two model parts."""

import hashlib
import http.server
import threading

import pytest

from offsuit_pilot import config, engine

FILES = {}


class Server(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        data = FILES[self.path.strip("/")]
        start = int(self.headers.get("Range", "bytes=0-")[6:-1])
        if start >= len(data):
            self.send_response(416)
            self.end_headers()
            return
        self.send_response(206 if start else 200)
        self.send_header("Content-Length", str(len(data) - start))
        self.end_headers()
        self.wfile.write(data[start : start + 40_000])  # and then hangs up, so that the rest has to be asked for again

    def log_message(self, *a):
        pass


@pytest.fixture
def home(tmp_path, monkeypatch):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    monkeypatch.setattr(engine, "HOME", tmp_path)
    monkeypatch.setattr(config, "HOME", tmp_path)
    monkeypatch.setattr(config, "SETTINGS", tmp_path / "config.json")
    monkeypatch.setattr(engine, "FILES", f"http://127.0.0.1:{server.server_port}/")
    monkeypatch.setattr(engine.time, "sleep", lambda seconds: None)
    first, second = b"a" * 90_000, b"b" * 30_000
    names = [name for name, _ in engine.PARTS]
    FILES.update({names[0]: first, names[1]: second})
    digest = lambda data: hashlib.sha256(data).hexdigest()
    monkeypatch.setattr(engine, "PARTS", [(names[0], digest(first)), (names[1], digest(second))])
    monkeypatch.setattr(engine, "MODEL_SHA", digest(first + second))
    yield tmp_path / "models"
    server.shutdown()


def quiet(title):
    return lambda done, total: None


def test_the_model_is_downloaded_and_joined(home):
    engine.install_model(quiet)
    assert (home / engine.MODEL).read_bytes() == b"a" * 90_000 + b"b" * 30_000
    assert [f.name for f in home.iterdir()] == [engine.MODEL]


def test_an_interrupted_join_is_repeated(home, monkeypatch):
    names = [name for name, _ in engine.PARTS]
    home.mkdir()
    (home / names[0]).write_bytes(b"a" * 90_000 + b"b" * 7)  # stopped after seven bytes
    (home / names[1]).write_bytes(b"b" * 30_000)
    (home / "joined").write_text("90000")
    engine.install_model(quiet)
    assert (home / engine.MODEL).stat().st_size == 120_000


def test_a_damaged_download_is_thrown_away(home):
    FILES[engine.PARTS[1][0]] = b"x" * 30_000
    with pytest.raises(config.Problem):
        engine.install_model(quiet)
    assert not (home / engine.MODEL).exists() and not (home / engine.PARTS[1][0]).exists()
