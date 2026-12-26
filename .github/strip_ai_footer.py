#!/usr/bin/env python3
"""Strip an integration's AI-attribution footer from a pull request body.

From lmmx/mibz2. Cloud agent sessions can only write PR bodies through a path that appends a
"Generated with/by" footer and a session link. The `no AI attribution` check calls this before
it reads the body, so the footer never has to be removed by hand. Only lines matching the
check's own pattern are removed, together with a `---` rule or blank lines left dangling at the
end; the rest of the body is kept byte for byte. The title is never edited: a title that
carries attribution was written that way, and the check still fails it.

Usage: strip_ai_footer.py < body > stripped   (exit 0 always)
"""

import re
import sys

TOOLS = "Claude|Anthropic|ChatGPT|GPT|OpenAI|Codex|Gemini|Copilot|Cursor|Devin"

# The one pattern: check_ai_attribution.py imports it.
PATTERN = re.compile(
    r"\b[a-z]+-session(-id|-url)?:"
    r"|claude\.ai/(code|chat|share)|chatgpt\.com/(codex|c|share)\b"
    r"|noreply@(anthropic|openai)\.com"
    rf"|\b(co-authored|assisted|generated)-by:.*({TOOLS})"
    rf"|generated (with|by) \[?({TOOLS})"
    r"|🤖",
    re.IGNORECASE,
)


def strip(body: str) -> str:
    """Return body without footer lines and the rule or blanks they leave dangling."""
    lines = body.split("\n")
    kept = [line for line in lines if not PATTERN.search(line)]
    if len(kept) == len(lines):
        return body
    # Drop what the footer leaves dangling at the end: blank lines and a rule.
    while kept and (not kept[-1].strip() or kept[-1].strip() == "---"):
        kept.pop()
    return "\n".join(kept) + ("\n" if kept else "")


if __name__ == "__main__":
    # bytes in, bytes out: no newline translation
    sys.stdout.buffer.write(strip(sys.stdin.buffer.read().decode()).encode())
