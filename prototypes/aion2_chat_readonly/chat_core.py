"""Parse only inbound public-chat STOMP messages into minimal chat records."""

from __future__ import annotations

import hashlib
import json
import time
from dataclasses import dataclass

MAX_FRAME_BYTES = 64 * 1024
MAX_CHAT_CHARS = 2_000


@dataclass(frozen=True)
class ChatLine:
    nickname: str
    text: str
    message_id: str


def _frames(data: bytes):
    """Yield (command, headers, body) for complete NUL-terminated frames."""
    if len(data) > MAX_FRAME_BYTES:
        return
    for chunk in data.split(b"\0"):
        chunk = chunk.lstrip(b"\r\n")
        if not chunk:
            continue
        header_bytes, separator, body = chunk.replace(b"\r\n", b"\n", 1).partition(b"\n\n")
        if not separator:
            header_bytes, separator, body = chunk.partition(b"\r\n\r\n")
        if not separator:
            continue
        try:
            lines = header_bytes.decode("utf-8").replace("\r\n", "\n").split("\n")
            command = lines[0].strip()
            headers = {}
            for line in lines[1:]:
                if ":" in line:
                    key, value = line.split(":", 1)
                    headers[key.strip().lower()] = value.strip()
            if "content-length" in headers:
                length = int(headers["content-length"])
                if length < 0 or length > len(body):
                    continue
                body = body[:length]
            yield command, headers, body
        except (UnicodeDecodeError, ValueError):
            continue


def public_chat_lines(data: bytes) -> list[ChatLine]:
    """Never return tokens, room IDs, private messages, or whole JSON bodies."""
    result = []
    for command, headers, body in _frames(data):
        if command != "MESSAGE" or len(body) > MAX_FRAME_BYTES:
            continue
        try:
            payload = json.loads(body.decode("utf-8"))
            if not isinstance(payload, dict):
                continue
            chat = payload.get("jsonData")
            if isinstance(chat, str):
                chat = json.loads(chat)
            if not isinstance(chat, dict):
                continue
            room = chat.get("gameRoomKeyInfo")
            if not isinstance(room, dict) or room.get("type") == "ONE_ON_ONE":
                continue
            if chat.get("receiverUserName"):
                continue
            nickname = chat.get("userName") or chat.get("alias")
            text = chat.get("content")
            if not isinstance(nickname, str) or not isinstance(text, str):
                continue
            nickname, text = nickname.strip(), text.strip()
            if not nickname or not text or len(text) > MAX_CHAT_CHARS:
                continue
            message_id = headers.get("message-id", "")
            result.append(ChatLine(nickname[:80], text, message_id[:128]))
        except (UnicodeDecodeError, json.JSONDecodeError):
            continue
    return result


class RecentMessages:
    """Bounded short-lived deduplication; identical later chat remains visible."""

    def __init__(self, ttl_seconds: float = 4, capacity: int = 2_000):
        self.ttl_seconds = ttl_seconds
        self.capacity = capacity
        self._seen: dict[str, float] = {}

    def accept(self, line: ChatLine, now: float | None = None) -> bool:
        now = time.monotonic() if now is None else now
        identity = line.message_id or hashlib.sha256(
            f"{line.nickname}\0{line.text}".encode("utf-8")
        ).hexdigest()
        if now - self._seen.get(identity, float("-inf")) < self.ttl_seconds:
            return False
        self._seen[identity] = now
        if len(self._seen) > self.capacity:
            self._seen = {
                key: timestamp
                for key, timestamp in self._seen.items()
                if now - timestamp < self.ttl_seconds
            }
            if len(self._seen) > self.capacity:
                for key in list(self._seen)[: len(self._seen) - self.capacity]:
                    del self._seen[key]
        return True
