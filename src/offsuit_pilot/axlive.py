"""A fast accessibility reader for a real iPhone on iOS 27, over USB. Installs no app on the phone.

The usual way is to subscribe to remoteAXService and wait 1 to 2.5 s for the phone to push a whole tree. This one keeps
the connection open and asks for just what is needed: the element under a point, its application, and then the chosen
attributes of every element, with one batch of parallel requests per tree level.
Request formats were checked against macOS's own AXPTranslatorRequest class and AXe's protocol notes (MIT).
"""

import asyncio
import contextlib
import inspect
import plistlib
import re
import time

from pymobiledevice3.dtx_service_provider import DtxServiceProvider
from pymobiledevice3.remote.userspace_tunnel import UserspaceRsdTunnel

UID = plistlib.UID
LABEL, FRAME, CHILDREN, APPLICATION = 3, 21, 9, 41
WANTED = [LABEL, FRAME, CHILDREN]
PRESS = 5


class Archive:
    """Builds a minimal NSKeyedArchive."""

    def __init__(self):
        self.objects, self.classes = ["$null"], {}

    def cls(self, name):
        if name not in self.classes:
            self.objects.append({"$classname": name, "$classes": [name, "NSObject"]})
            self.classes[name] = UID(len(self.objects) - 1)
        return self.classes[name]

    def add(self, v):
        if v is None:
            return UID(0)
        slot = len(self.objects)
        self.objects.append(None)
        if isinstance(v, tuple):  # a point
            v = {"$class": self.cls("NSValue"), "NS.pointval": self.add("{%g, %g}" % v), "NS.special": 1}
        elif isinstance(v, list):
            v = {"$class": self.cls("NSArray"), "NS.objects": [self.add(i) for i in v]}
        elif isinstance(v, dict):
            v = {
                "$class": self.cls("NSDictionary"),
                "NS.keys": [self.add(k) for k in v],
                "NS.objects": [self.add(i) for i in v.values()],
            }
        elif isinstance(v, Element):
            v = {
                "$class": self.cls("AXPTranslationObject"),
                "bridgeDelegateToken": UID(0),
                "rawElementData": UID(0),
                "didPopuldateAppInfo": False,
                "isApplicationElement": False,
                "pid": v.pid,
                "objectID": self.add(v.oid),
            }
        self.objects[slot] = v
        return UID(slot)


class Element:
    __slots__ = ("pid", "oid")

    def __init__(self, pid, oid):
        self.pid, self.oid = pid, oid

    def __eq__(self, o):
        return isinstance(o, Element) and (self.pid, self.oid) == (o.pid, o.oid)

    def __hash__(self):
        return hash((self.pid, self.oid))


def request(kind, element=None, attribute=0, parameters=None, action=0):
    a = Archive()
    root = len(a.objects)
    a.objects.append(None)
    a.objects[root] = {
        "requestType": kind,
        "attributeType": attribute,
        "actionType": action,
        "clientType": 2,
        "translation": a.add(element),
        "parameters": a.add(parameters),
        "$class": a.cls("AXPTranslatorRequest"),
    }
    return plistlib.dumps(
        {"$archiver": "NSKeyedArchiver", "$version": 100000, "$top": {"root": UID(root)}, "$objects": a.objects},
        fmt=plistlib.FMT_BINARY,
    )


def decode(data):
    """Archive to plain Python values; unknown classes become dicts with a "class" key."""
    p = plistlib.loads(data)
    objects, seen = p["$objects"], {}

    def get(v):
        if not isinstance(v, UID):
            return v
        i = v.data
        if i == 0:
            return None
        if i in seen:
            return seen[i]
        o = objects[i]
        if not isinstance(o, dict) or "$class" not in o:
            seen[i] = o
            return o
        name = objects[o["$class"].data]["$classname"]
        if name in ("NSArray", "NSMutableArray", "NSSet", "NSMutableSet", "NSOrderedSet"):
            seen[i] = out = []
            out += [get(x) for x in o["NS.objects"]]
        elif name in ("NSDictionary", "NSMutableDictionary"):
            seen[i] = out = {}
            out.update({get(k): get(x) for k, x in zip(o["NS.keys"], o["NS.objects"])})
        elif name == "AXPTranslationObject":
            seen[i] = out = Element(o.get("pid"), get(o.get("objectID")))
        elif name in ("NSString", "NSMutableString"):
            seen[i] = out = o.get("NS.string")
        elif name in ("NSAttributedString", "NSMutableAttributedString"):
            seen[i] = out = get(o.get("NSString"))
        elif name == "NSValue":
            text = next((get(o[k]) for k in ("NS.rectval", "NS.pointval", "NS.sizeval") if k in o), "")
            seen[i] = out = [float(n) for n in re.findall(r"-?\d+(?:\.\d+)?(?:e-?\d+)?", str(text))]
        elif name == "NSURL":
            seen[i] = out = get(o.get("NS.relative"))
        else:
            seen[i] = out = {"class": name}
            out.update({k: get(x) for k, x in o.items() if k != "$class"})
        return out

    return get(p["$top"]["root"])


class LostReply(RuntimeError):
    """The phone did not answer. The connection has been renewed; read again."""


class _Provider(DtxServiceProvider):
    SERVICE_NAME = RSD_SERVICE_NAME = "com.apple.accessibility.axAuditDaemon.remoteAXService"


class LiveTree:
    """Holds the tunnel and one accessibility connection. Never sends `clientNeedsAccessibility: NO`: others report that it stops the phone's daemon."""

    def __init__(self, rsd=None, subscribe=True):
        self.rsd, self.subscribe, self.tunnel, self.times = rsd, subscribe, None, {}
        self.waiting, self.pushes, self.other = [], [], []
        self.lock = asyncio.Lock()

    async def __aenter__(self):
        t = time.perf_counter()
        if self.rsd is None:
            self.tunnel = UserspaceRsdTunnel(autopair=False)
            self.rsd = await self.tunnel.aopen()
        self.times["tunnel"] = (time.perf_counter() - t) * 1000
        self.lost = 0
        await self._connect()
        return self

    async def _connect(self):
        t = time.perf_counter()
        self.provider = _Provider(self.rsd)
        await self.provider.connect()
        self.queue, self.waiting = asyncio.Queue(), []
        self.provider.dtx.ctx["control_dispatch_queue"] = self.queue
        self.channel = self.provider.dtx._ctrl_channel
        self.pump = asyncio.create_task(self._pump())
        if self.subscribe:
            await self.channel.invoke("clientNeedsAccessibility:", True, expects_reply=False)
        self.times["service"] = (time.perf_counter() - t) * 1000

    async def _reconnect(self):
        """After a lost reply. A late one would be matched to the wrong request, so the old connection cannot be kept."""
        self.lost += 1
        self.pump.cancel()
        with contextlib.suppress(Exception):
            await asyncio.wait_for(self.provider.close(), 1)
        await self._connect()

    async def __aexit__(self, *a):
        self.pump.cancel()
        with contextlib.suppress(Exception):
            await self.provider.close()
        if self.tunnel:
            r = (getattr(self.tunnel, "aclose", None) or self.tunnel.close)()
            if inspect.isawaitable(r):
                await r

    async def _pump(self):
        while True:
            name, args = await self.queue.get()
            if name != "processDataFromRemoteDevice:" or not args:
                self.other.append(name)
                continue
            raw = args[0]
            raw = raw.get("value", raw) if isinstance(raw, dict) else raw
            raw = bytes(raw) if isinstance(raw, (bytes, bytearray)) else bytes(getattr(raw, "data", raw))
            try:
                reply = decode(raw)
            except Exception as error:  # a reply that cannot be read must not stop the ones behind it
                self.other.append(f"undecodable: {type(error).__name__}: {error}")
                reply = {"error": "undecodable", "associatedRequestType": 5}
            if reply.get("treeDump") or reply.get("associatedRequestType") in (11, None) or reply.get("notification"):
                self.pushes.append((time.perf_counter(), len(raw), reply))
            elif self.waiting:
                future = self.waiting.pop(0)
                if not future.done():
                    future.set_result((reply, len(raw)))

    async def ask(self, bodies, timeout=0.7):
        """Sends requests together. Replies carry no name for their request, so the order they come back in is the match."""
        async with self.lock:
            loop, futures = asyncio.get_running_loop(), []
            for body in bodies:
                f = loop.create_future()
                self.waiting.append(f)
                futures.append(f)
                await self.channel.invoke("processDataFromHost:", body, expects_reply=False)
            try:
                return await asyncio.wait_for(asyncio.gather(*futures), timeout)
            except TimeoutError:
                await self._reconnect()
                raise LostReply(
                    f"no answer to {sum(not f.done() for f in futures)} of {len(futures)} requests"
                ) from None

    async def at(self, x, y, display=1):
        ((r, _),) = await self.ask([request(6, parameters={"point": (float(x), float(y)), "displayId": display})])
        return r

    async def application(self, element):
        ((r, _),) = await self.ask([request(2, element, APPLICATION)])
        return r

    async def tree(self, wanted=WANTED, point=(201, 437), limit=400):
        """Every accessibility element of the front app, with the milliseconds each step took."""
        t0 = time.perf_counter()
        hit = (await self.at(*point)).get("resultData")
        t1 = time.perf_counter()
        if not isinstance(hit, Element):
            raise RuntimeError("nothing under the point")
        app = (await self.application(hit)).get("resultData")
        app = app if isinstance(app, Element) else hit
        t2 = time.perf_counter()
        nodes, level, seen, levels, size = [], [(app, 0, None)], {app}, [], 0
        while level and len(nodes) < limit:
            t = time.perf_counter()
            replies = await self.ask([request(5, e, parameters={"attributes": wanted}) for e, _, _ in level])
            following = []
            for (e, depth, parent), (reply, n) in zip(level, replies):
                values = reply.get("resultData") or {}
                size += n
                nodes.append(
                    {"element": e, "depth": depth, "parent": parent, "error": reply.get("error"), "values": values}
                )
                for c in values.get(CHILDREN) or []:
                    if isinstance(c, Element) and c not in seen:
                        seen.add(c)
                        following.append((c, depth + 1, len(nodes) - 1))
            levels.append((len(level), (time.perf_counter() - t) * 1000))
            level = following
        return nodes, {
            "total": (time.perf_counter() - t0) * 1000,
            "hit": (t1 - t0) * 1000,
            "app": (t2 - t1) * 1000,
            "levels": levels,
            "bytes": size,
        }

    async def press(self, element):
        """Presses an element the way VoiceOver does."""
        ((reply, _),) = await self.ask([request(7, element, action=PRESS)], timeout=3)
        return reply
