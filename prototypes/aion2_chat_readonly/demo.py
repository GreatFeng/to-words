"""Offline smoke test; no proxy, game, network, or certificate needed."""

from __future__ import annotations

import json
import sys
from pathlib import Path

from chat_core import RecentMessages, public_chat_lines
from translation import Translator

payload = {
    "jsonData": {
        "userName": "테스트유저",
        "content": "오늘도 좋은 하루 보내세요",
        "gameRoomKeyInfo": {"type": "WORLD"},
    }
}
frame = (
    "MESSAGE\ndestination:/chat\nmessage-id:offline-1\n\n"
    + json.dumps(payload, ensure_ascii=False)
    + "\0"
).encode("utf-8")


def main():
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="backslashreplace")
    messages = public_chat_lines(frame)
    recent = RecentMessages()
    translator = Translator(database=Path(__file__).resolve().parents[2] / "to_words.db")
    try:
        for message in messages:
            if recent.accept(message):
                translated, origin = translator.translate(message.text)
                print(f"{message.nickname}: {message.text}")
                print(f"↳ {translated or '[无本地译文]'} {origin}")
        assert messages and not recent.accept(messages[0])
        print("离线解析与去重通过；未连接游戏或翻译 API。")
    finally:
        translator.close()


if __name__ == "__main__":
    main()
