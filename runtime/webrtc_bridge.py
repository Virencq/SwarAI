"""Private loopback WebRTC transport for SwarAI; no inference or internet service."""
import asyncio
import fractions
import hmac
import io
import json
import os
import time
import wave
from collections import deque

import av
import numpy as np
from aiohttp import ClientSession, ClientTimeout, WSMsgType, web
from aiortc import AudioStreamTrack, RTCConfiguration, RTCPeerConnection, RTCSessionDescription
from aiortc.mediastreams import MediaStreamError

MAX_WAV = 4 * 1024 * 1024
MAX_PLAYBACK = 48000 * 2 * 8
PCM_FRAME = 640  # 20ms, mono signed little-endian 16kHz
MAX_PEER_SECONDS = 1800


class Playback(AudioStreamTrack):
    """Paced 48 kHz outgoing audio; bounded queue and explicit barge-in clear."""
    def __init__(self):
        super().__init__()
        self.buffer = bytearray()
        self.pts = 0
        self.started = None

    def clear(self):
        self.buffer.clear()

    def append(self, wav):
        if len(wav) > MAX_WAV:
            raise ValueError("oversized synthesis packet")
        with wave.open(io.BytesIO(wav), "rb") as reader:
            channels, rate = reader.getnchannels(), reader.getframerate()
            if reader.getsampwidth() != 2 or channels not in (1, 2) or not 8000 <= rate <= 48000:
                raise ValueError("invalid synthesis PCM")
            pcm = np.frombuffer(reader.readframes(reader.getnframes()), dtype="<i2")
        pcm = pcm.reshape(-1, channels).astype(np.float32).mean(axis=1)
        if not len(pcm):
            return
        count = len(pcm) * 48000 // rate
        if count * 2 + len(self.buffer) > MAX_PLAYBACK:
            raise ValueError("playback queue full")
        # Small bounded mono utterances; no external ffmpeg process.
        dest = np.arange(count, dtype=np.float64) * rate / 48000
        self.buffer.extend(np.interp(dest, np.arange(len(pcm)), pcm).astype("<i2").tobytes())

    async def recv(self):
        if self.readyState != "live":
            raise MediaStreamError
        if self.started is None:
            self.started = time.monotonic()
        await asyncio.sleep(max(0, self.started + self.pts / 48000 - time.monotonic()))
        count = 960 * 2
        data = bytes(self.buffer[:count])
        del self.buffer[:count]
        frame = av.AudioFrame(format="s16", layout="mono", samples=960)
        frame.planes[0].update(data.ljust(count, b"\x00"))
        frame.sample_rate = 48000
        frame.time_base = fractions.Fraction(1, 48000)
        frame.pts = self.pts
        self.pts += 960
        return frame


class Peer:
    def __init__(self, owner, mode):
        self.owner = owner
        self.mode = mode
        self.pc = RTCPeerConnection(RTCConfiguration(iceServers=[]))
        self.playback = Playback() if mode == "conversation" else None
        self.ws = None
        self.channel = None
        self.events = deque(maxlen=32)
        self.tasks = set()
        self.closed = False
        self.audio_seen = False

    def task(self, coroutine):
        task = asyncio.create_task(coroutine)
        self.tasks.add(task)
        def finished(done):
            self.tasks.discard(done)
            if not done.cancelled():
                # Consume errors without logging private speech or credentials.
                done.exception()
        task.add_done_callback(finished)
        return task

    def event(self, message):
        if len(message) > 64 * 1024:
            raise ValueError("oversized event")
        if self.channel and self.channel.readyState == "open":
            if self.channel.bufferedAmount > 256 * 1024:
                raise ValueError("data channel congested")
            self.channel.send(message)
        else:
            self.events.append(message)

    async def close(self):
        if self.closed:
            return
        self.closed = True
        current = asyncio.current_task()
        for task in list(self.tasks):
            if task != current:
                task.cancel()
        if self.ws:
            await self.ws.close()
        if self.playback:
            self.playback.stop()
        await self.pc.close()
        self.owner.discard(self)

    async def expire(self):
        await asyncio.sleep(MAX_PEER_SECONDS)
        await self.close()

    async def consume_audio(self, track):
        resampler = av.AudioResampler(format="s16", layout="mono", rate=16000)
        buffer = bytearray()
        try:
            while not self.closed:
                frame = await asyncio.wait_for(track.recv(), timeout=30)
                for out in resampler.resample(frame):
                    buffer.extend(out.to_ndarray().astype("<i2", copy=False).tobytes())
                size = PCM_FRAME * 5 if self.mode == "native_stt" else PCM_FRAME
                while len(buffer) >= size:
                    await asyncio.wait_for(self.ws.send_bytes(bytes(buffer[:size])), timeout=5)
                    del buffer[:size]
        except (MediaStreamError, asyncio.TimeoutError):
            if self.mode == "native_stt" and self.ws and not self.ws.closed:
                if buffer:
                    await self.ws.send_bytes(bytes(buffer))
                await self.ws.send_str("commit")
                await asyncio.sleep(1)
        finally:
            await self.close()

    async def receive_events(self):
        try:
            async for message in self.ws:
                if message.type == WSMsgType.TEXT:
                    event = json.loads(message.data)
                    if self.playback and event.get("type") in (
                        "speech_started", "interrupted", "audio_cancelled"
                    ):
                        self.playback.clear()
                    self.event(message.data)
                elif message.type == WSMsgType.BINARY and self.playback:
                    if len(message.data) < 12:
                        raise ValueError("invalid synthesis frame")
                    self.playback.append(message.data[12:])
                elif message.type in (WSMsgType.CLOSE, WSMsgType.ERROR):
                    break
        finally:
            await self.close()

    async def setup(self, session, data, port):
        mode = self.mode
        path = "/v1/realtime/stt" if mode == "native_stt" else "/v1/realtime?partial=true"
        self.ws = await session.ws_connect(
            f"http://127.0.0.1:{port}{path}",
            headers={"Authorization": data["authorization"]}, protocols=("swarai.v1",),
            params={"voice": data.get("voice", "charvi")} if mode == "conversation" else None,
            max_msg_size=MAX_WAV + 12, heartbeat=15,
        )

        @self.pc.on("datachannel")
        def datachannel(channel):
            if self.channel is not None or channel.label != "swarai":
                channel.close()
                return
            self.channel = channel
            def flush():
                queued = list(self.events)
                self.events.clear()
                for message in queued:
                    self.event(message)
            @channel.on("open")
            def opened():
                flush()
            # On the receiving peer, channel may already be open.
            if channel.readyState == "open":
                flush()

            @channel.on("message")
            def control(message):
                allowed = "commit" if mode == "native_stt" else "interrupt"
                if isinstance(message, str) and message == allowed:
                    async def forward():
                        try:
                            await asyncio.wait_for(self.ws.send_str(message), timeout=5)
                        except Exception:
                            await self.close()
                    # Avoid unbounded queued control tasks.
                    if len(self.tasks) < 8:
                        self.task(forward())

            @channel.on("close")
            def closed():
                self.task(self.close())

        @self.pc.on("track")
        def track_received(track):
            if track.kind == "audio" and not self.audio_seen:
                self.audio_seen = True
                self.task(self.consume_audio(track))
            else:
                track.stop()

        @self.pc.on("connectionstatechange")
        async def connection_state():
            if self.pc.connectionState in ("failed", "closed", "disconnected"):
                await self.close()

        await self.pc.setRemoteDescription(RTCSessionDescription(sdp=data["sdp"], type="offer"))
        if self.playback:
            self.pc.addTrack(self.playback)
        answer = await self.pc.createAnswer()
        await self.pc.setLocalDescription(answer)  # non-trickle ICE, host candidates only
        self.task(self.receive_events())
        self.task(self.expire())
        return {"sdp": self.pc.localDescription.sdp, "type": self.pc.localDescription.type}


def make_app(token, port):
    if len(token) != 64:
        raise ValueError("private bridge token must be generated by SwarAI")
    app = web.Application(client_max_size=128 * 1024)
    peers = set()
    app["peers"] = peers

    def authorized(request):
        return hmac.compare_digest(request.headers.get("Authorization", ""), "Bearer " + token)

    async def health(request):
        if not authorized(request):
            raise web.HTTPUnauthorized()
        return web.json_response({"status": "ok"})

    async def offer(request):
        if not authorized(request):
            raise web.HTTPUnauthorized()
        data = await request.json()
        if (not isinstance(data, dict) or data.get("type") != "offer"
                or data.get("mode") not in ("native_stt", "conversation")
                or data.get("voice", "charvi") not in ("charvi", "satvik", "kokoro_beta", "kokoro_psi")
                or not isinstance(data.get("sdp"), str) or len(data["sdp"]) > 65536
                or not isinstance(data.get("authorization"), str)
                or not data["authorization"].startswith("Bearer ")
                or len(data["authorization"]) > 300):
            raise web.HTTPBadRequest()
        if peers:
            raise web.HTTPTooManyRequests()
        peer = Peer(peers, data["mode"])
        peers.add(peer)
        try:
            answer = await asyncio.wait_for(peer.setup(app["http"], data, port), timeout=25)
            return web.json_response(answer)
        except Exception:
            await peer.close()
            raise web.HTTPBadGateway(text="Local WebRTC negotiation failed")

    async def startup(app):
        app["http"] = ClientSession(timeout=ClientTimeout(total=None, sock_connect=5))

    async def cleanup(app):
        await asyncio.gather(*(p.close() for p in list(peers)), return_exceptions=True)
        await app["http"].close()

    app.on_startup.append(startup)
    app.on_cleanup.append(cleanup)
    app.router.add_get("/health", health)
    app.router.add_post("/offer", offer)
    return app


if __name__ == "__main__":
    web.run_app(make_app(os.environ["SWARAI_RTC_PRIVATE_TOKEN"],
                         int(os.environ["SWARAI_RTC_API_PORT"])),
                host="127.0.0.1", port=8788, access_log=None, print=None)
