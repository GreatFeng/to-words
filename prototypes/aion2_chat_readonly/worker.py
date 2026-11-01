"""Translate minimal chat lines sent over a local pipe by the mitmproxy addon."""

from __future__ import annotations

import json
import os
import sys
from pathlib import Path

from translation import Translator


def main():
    if hasattr(sys.stdin, "reconfigure"):
        sys.stdin.reconfigure(encoding="utf-8", errors="strict")
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="backslashreplace")
    database = Path(
        os.environ.get("TW_CHAT_DB", str(Path(__file__).resolve().parents[2] / "to_words.db"))
    )
    key = (
        os.environ.get("TW_CHAT_DEEPSEEK_API_KEY", "")
        if os.environ.get("TW_CHAT_ENABLE_AI") == "1"
        else ""
    )
    translator = Translator(
        source=os.environ.get("TW_CHAT_SOURCE_LANGUAGE", "ko"),
        target=os.environ.get("TW_CHAT_TARGET_LANGUAGE", "cn"),
        database=database,
        ai_key=key,
    )
    try:
        for raw in sys.stdin:
            try:
                message = json.loads(raw)
                nickname, text = message["nickname"], message["text"]
                if not isinstance(nickname, str) or not isinstance(text, str):
                    continue
                translated, origin = translator.translate(text)
                if translated is None:
                    print(f"[聊天] {nickname}: {text}  [无本地译文]", flush=True)
                else:
                    print(f"[聊天] {nickname}: {text}\n       ↳ {translated} [{origin}]", flush=True)
            except (json.JSONDecodeError, KeyError, TypeError):
                continue
    finally:
        translator.close()


if __name__ == "__main__":
    main()
