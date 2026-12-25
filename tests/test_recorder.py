"""A recording must never go on after the program has ended."""

import asyncio
import uuid

import pytest

from offsuit_pilot import phone


class Camera:
    """The phone's side: one recording at a time, which only its identifier can end."""

    running, log = None, []

    def __init__(self, rsd):
        pass

    async def __aenter__(self):
        return self

    async def __aexit__(self, *a):
        pass

    async def start_screen_recording(self, codec):
        if Camera.running:
            raise phone.errors.PyMobileDevice3Exception("A screen recording is already in progress.")
        Camera.running = uuid.uuid4()
        return Camera.running

    async def cancel_screen_recording(self, video_id):
        if video_id == Camera.running:
            Camera.running = None


@pytest.fixture
def recorder(monkeypatch, tmp_path):
    monkeypatch.setattr(phone, "ScreenCaptureService", Camera)
    monkeypatch.setattr(phone, "HOME", tmp_path)
    monkeypatch.setattr(Camera, "running", None)
    told = []
    make = lambda: phone.Recorder(None, tmp_path, lambda kind, **facts: told.append((kind, facts)))
    make.told = told
    return make


def test_it_is_cancelled_when_the_program_is_stopped(recorder):
    async def play():
        async with recorder() as film:
            await film.start(1)
            await asyncio.sleep(30)

    async def go():
        task = asyncio.create_task(play())
        await asyncio.sleep(0.05)
        assert Camera.running
        task.cancel()
        with pytest.raises(asyncio.CancelledError):
            await task

    asyncio.run(go())
    assert Camera.running is None


def test_one_that_was_left_running_is_ended_by_the_next_run(recorder):
    async def go():
        crashed = recorder()
        await crashed.start(1)
        async with recorder() as film:
            assert Camera.running is None
            await film.start(1)
            assert Camera.running
            await film.stop(keep=False)

    asyncio.run(go())


def test_play_goes_on_when_the_phone_is_recording_already(recorder):
    Camera.running = uuid.uuid4()
    asyncio.run(recorder().start(1))
    assert recorder.told[0][0] == "note" and "already" in recorder.told[0][1]["text"]
