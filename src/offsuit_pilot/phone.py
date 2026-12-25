"""The phone: connecting to it, getting it ready, and one held connection that reads, presses, swipes and records."""

import asyncio
import contextlib
import time

from pymobiledevice3 import exceptions as errors
from pymobiledevice3.lockdown import create_using_usbmux
from pymobiledevice3.remote.core_device.app_service import AppServiceService
from pymobiledevice3.remote.core_device.hid_service import (
    DIGITIZER_EVENT_END,
    DIGITIZER_EVENT_POSITION,
    DIGITIZER_EVENT_START,
    IndigoHIDService,
)
from pymobiledevice3.remote.core_device.screen_capture_service import ScreenCaptureService
from pymobiledevice3.remote.userspace_tunnel import UserspaceRsdTunnel
from pymobiledevice3.services.amfi import AmfiService
from pymobiledevice3.services.mobile_image_mounter import MobileImageMounterService, auto_mount
from pymobiledevice3.usbmux import list_devices

from offsuit_pilot.axlive import FRAME, LABEL, LiveTree
from offsuit_pilot.config import Problem

APP = "com.offsuit.offline"
SIZE = (402, 874)  # the screen in points; the table's layout is only known for this size

# Controls that are never pressed, whatever any model says: they spend credits, chips or money, or lead to real people.
NEVER = ("skip hand", "buy", "cash games", "create an account", "unlock")


async def check_usb() -> None:
    if not any(d.is_usb for d in await list_devices()):
        raise Problem("No iPhone found. Connect it with a USB cable and unlock it.")


async def prepare(say, pair: bool) -> None:
    """Checks the phone, and loads Apple's developer image if it is not there. Safe to run again at any time."""
    await check_usb()
    try:
        lockdown = await create_using_usbmux(autopair=pair, pair_timeout=60)
    except errors.PairingDialogResponsePendingError:
        raise Problem("Tap Trust on the iPhone, enter its passcode there, and run this again.") from None
    except errors.UserDeniedPairingError:
        raise Problem("The iPhone was told not to trust this computer. Reconnect the cable and tap Trust.") from None
    except (errors.PairingError, errors.NotPairedError, errors.InvalidHostIDError):
        raise Problem(
            "This computer is not trusted by the iPhone yet. Unlock it and run: offsuit-pilot setup"
        ) from None
    except errors.PasscodeRequiredError:
        raise Problem("Unlock the iPhone and run this again.") from None
    try:
        version = lockdown.product_version
        if int(version.split(".")[0]) < 27:
            raise Problem(f"This iPhone has iOS {version}. iOS 27 or later is needed.")
        say(f"iPhone connected, iOS {version}")
        async with MobileImageMounterService(lockdown) as mounter:
            developer = await mounter.query_developer_mode_status()
        if not developer:
            with contextlib.suppress(Exception):  # makes the switch appear in Settings
                await AmfiService(lockdown).reveal_developer_mode_option_in_ui()
            raise Problem(
                "Developer Mode is off. On the iPhone, open Settings > Privacy & Security > Developer Mode, turn it on, "
                "let the phone restart, unlock it and confirm. Then run this again."
            )
        say("Developer Mode is on")
    finally:
        await lockdown.close()
    async with tunnel() as rsd:
        try:
            await auto_mount(rsd)
            say("Apple's developer image loaded")
        except errors.AlreadyMountedError:
            say("Apple's developer image was already loaded")
        except errors.PyMobileDevice3Exception as error:
            raise Problem(
                f"The developer image could not be loaded ({type(error).__name__}). Is the phone unlocked "
                "and this computer online?"
            ) from None


@contextlib.asynccontextmanager
async def tunnel():
    """A private network link to the phone. Needs no administrator rights."""
    link = UserspaceRsdTunnel(autopair=False)
    try:
        rsd = await link.aopen()
    except errors.PyMobileDevice3Exception as error:
        raise Problem(
            f"The iPhone did not answer ({type(error).__name__}). Unlock it and reconnect the cable."
        ) from None
    try:
        yield rsd
    finally:
        await (getattr(link, "aclose", None) or link.close)()


def picture(reply) -> bytes | None:
    """The image somewhere inside a screenshot reply."""
    if isinstance(reply, bytes | bytearray):
        return bytes(reply) if len(reply) > 1000 else None
    if isinstance(reply, dict):
        return next(filter(None, map(picture, reply.values())), None)


class Phone:
    """Reads labels through accessibility, looks at the cards through screenshots, and touches the screen."""

    def __init__(self, rsd):
        self.rsd, self.barred = rsd, []

    async def __aenter__(self):
        self.open = contextlib.AsyncExitStack()
        try:
            self.live = await self.open.enter_async_context(LiveTree(self.rsd))
            self.camera = await self.open.enter_async_context(ScreenCaptureService(self.rsd))
            self.finger = await self.open.enter_async_context(IndigoHIDService(self.rsd))
        except errors.InvalidServiceError:
            await self.open.aclose()
            raise Problem("The phone's developer services are missing. Run: offsuit-pilot setup") from None
        return self

    async def __aexit__(self, *a):
        with contextlib.suppress(Exception):
            await asyncio.wait_for(self.open.aclose(), 5)

    async def launch(self) -> None:
        """Brings Offsuit to the front, without restarting it."""
        async with AppServiceService(self.rsd) as apps:
            try:
                await apps.launch_application(APP, kill_existing=False)
            except errors.PyMobileDevice3Exception:
                raise Problem("Offsuit could not be opened. Is it installed, and is the iPhone unlocked?") from None

    async def read(self) -> tuple[list, float]:
        """What is on the screen as [(label, [x, y, width, height], element)], and the milliseconds it took.

        Stops when another app is in front, so nothing outside Offsuit is ever read or touched.
        """
        away = blank = 0
        while True:
            try:
                nodes, times = await self.live.tree()
            except RuntimeError:  # the screen changed during the read, or the phone is locked
                blank += 1
                if blank > 60:
                    raise Problem("The screen cannot be read. Is the iPhone unlocked?") from None
                await asyncio.sleep(0.05)
                continue
            if nodes[0]["values"].get(LABEL) != "Offsuit":  # a redraw can leave the app nameless for one read
                away += 1
                if away > 4:
                    raise Problem("Offsuit is no longer in front, so I stopped.")
                await asyncio.sleep(0.1)
                continue
            boxes = [
                (str(n["values"].get(LABEL) or ""), [round(v) for v in n["values"].get(FRAME) or [0] * 4], n["element"])
                for n in nodes[1:]
            ]
            self.barred = [element for label, _, element in boxes if label.lower().startswith(NEVER)]
            return boxes, times["total"]

    async def look(self) -> bytes:
        """A screenshot, as PNG."""
        return picture(await asyncio.wait_for(self.camera.capture_screenshot(), 8))

    async def press(self, element) -> None:
        if element in self.barred:
            raise RuntimeError("Refused: this control spends credits, chips or money, or leads to real people.")
        await self.live.press(element)

    async def fold(self) -> None:
        """A finger swipe up on the cards. Offsuit has no other way to fold."""
        await self.finger.drag(0.3, 0.87, 0.3, 0.55, 10, 0.12)

    async def drag(self, x1, y1, x2, y2, seconds=0.35) -> None:
        w, h = SIZE
        await self.finger.drag(x1 / w, y1 / h, x2 / w, y2 / h, 14, seconds)

    async def slide(self, x, to, y) -> None:
        """Moves a slider knob to an exact spot. It goes 40 points too far first: tiny moves do not count as a drag."""
        w, h = SIZE
        far = to + 40 if to < w / 2 else to - 40
        path = [x + (far - x) * k / 4 for k in range(1, 5)] + [far + (to - far) * k / 5 for k in range(1, 6)] + [to, to]
        await self.finger.send_digitizer(x / w, y / h, DIGITIZER_EVENT_START)
        for point in path:
            await asyncio.sleep(0.012)
            await self.finger.send_digitizer(point / w, y / h, DIGITIZER_EVENT_POSITION)
        await asyncio.sleep(0.03)
        await self.finger.send_digitizer(to / w, y / h, DIGITIZER_EVENT_END)


class Recording:
    """A video of the screen, made by the phone itself, so it costs the player no speed. Leaves nothing on the phone."""

    def __init__(self, rsd, path):
        self.rsd, self.path = rsd, path

    async def __aenter__(self):
        self.camera = await ScreenCaptureService(self.rsd).__aenter__()
        self.id = await self.camera.start_screen_recording(codec="h264")
        self.started = time.time()
        return self

    async def __aexit__(self, *a):
        try:
            video = await self.camera.stop_screen_recording(self.id)
            with open(self.path, "wb") as f:
                async for chunk in video.generator:
                    f.write(chunk)
        finally:
            await self.camera.__aexit__(None, None, None)
