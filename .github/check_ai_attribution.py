#!/usr/bin/env python3
"""The attribution gate: no AI attribution in commits, PR titles or bodies, or merge messages.

  check_ai_attribution.py ci                 in Actions (.github/workflows/no-ai-attribution.yml)
  check_ai_attribution.py range A..B         before a push: the commits' identities and messages
  check_ai_attribution.py message < message  before a merge: the title and message it will use

Exit 0: clean. Exit 1: a violation. Exit 2: something could not be read, which is never clean.

**Identities.** Only the owner, his agents and the repository's bots can push a branch here, so
there every author and committer must be on the lists below. A fork's commits are other people's:
on a fork's PR, and on master once one is merged, only an AI tool's identity is refused.
"""

import json
import os
import re
import subprocess
import sys

from strip_ai_footer import PATTERN

OWNER = {
    ("Louis Maddox", "louismmx@gmail.com"),
    # GitHub's merges and web edits, and the Work tasks' connector (PROTOCOL.md §6)
    ("Louis Maddox", "lmmx@users.noreply.github.com"),
    ("Louis Maddox", "2979452+lmmx@users.noreply.github.com"),
    ("lmmx", "lmmx@users.noreply.github.com"),
}
# Automation, not agents: release and benchmark commits, and pre-commit.ci's fixes and updates
BOTS = {
    ("github-actions[bot]", "41898282+github-actions[bot]@users.noreply.github.com"),
    ("pre-commit-ci[bot]", "66853113+pre-commit-ci[bot]@users.noreply.github.com"),
}
# GitHub commits a merge or a web edit; it never authors one
GITHUB = {("GitHub", "noreply@github.com")}

AI_NAME = re.compile(r"(claude code|codex|chatgpt|(github )?copilot|cursor agent)", re.IGNORECASE)
AI_EMAIL = re.compile(
    r".*@(.*\.)?(anthropic|openai)\.com|cursoragent@cursor\.com"
    r"|(\d+\+)?(copilot|[\w-]*(claude|codex|copilot|cursor|devin|gemini)[\w-]*\[bot\])"
    r"@users\.noreply\.github\.com",
    re.IGNORECASE,
)
# GitHub starts no push or pull_request workflow for these, this gate included
SKIP_CI = re.compile(
    r"\[(skip ci|ci skip|no ci|skip actions|actions skip)\]|^skip-checks:\s*true", re.IGNORECASE
)
SHA = re.compile(r"[0-9a-f]{40}")


class Unreadable(Exception):
    """The metadata could not be read, so nothing can be said of it."""


def run(*cmd):
    try:
        return subprocess.run(cmd, check=True, capture_output=True).stdout.decode()
    except (OSError, subprocess.CalledProcessError, UnicodeDecodeError) as e:
        err = getattr(e, "stderr", None) or b""
        raise Unreadable(f"{' '.join(cmd[:4])}: {e} {err.decode(errors='replace')}") from e


def text_problems(text):
    """Every line of a message, title or body that carries attribution."""
    return [f"AI attribution: {line.strip()}" for line in text.split("\n") if PATTERN.search(line)]


def message_problems(text):
    """A commit or merge message: attribution, or an instruction that would skip this gate."""
    skips = [line.strip() for line in text.split("\n") if SKIP_CI.search(line)]
    return text_problems(text) + [f"skips CI, and this gate with it: {line}" for line in skips]


def identity_problems(role, name, email, strict):
    who = f"{role} {name} <{email}>"
    if AI_NAME.fullmatch(name) or AI_EMAIL.fullmatch(email):
        return [f"AI identity: {who}"]
    allowed = OWNER | BOTS | (GITHUB if role == "committer" else set())
    if strict and (name, email) not in allowed:
        return [f"not the owner's identity or a known bot's: {who}"]
    return []


def commit_problems(revs, strict):
    """(commits checked, problems) over every commit of `revs`, a git range or one commit."""
    if run("git", "rev-parse", "--is-shallow-repository").strip() != "false":
        raise Unreadable("a shallow clone hides commits: fetch the full history")
    commits = run("git", "rev-list", revs, "--").split()
    if not commits:
        raise Unreadable(f"no commits in {revs}")
    problems = []
    for c in commits:
        fields = run("git", "show", "-s", "--format=%an%x00%ae%x00%cn%x00%ce%x00%B", c).split(
            "\0", 4
        )
        if len(fields) != 5:
            raise Unreadable(f"commit {c}: malformed metadata")
        an, ae, cn, ce, message = fields
        found = (
            identity_problems("author", an, ae, strict)
            + identity_problems("committer", cn, ce, strict)
            + message_problems(message)
        )
        problems += [f"commit {c[:12]}: {p}" for p in found]
    return len(commits), problems


def live_pr(repo, number):
    """The PR's title and body now: the event's payload goes stale once the footer is stripped."""
    try:
        pull = json.loads(run("gh", "api", f"repos/{repo}/pulls/{number}"))
        title, body = pull["title"], pull["body"] or ""
    except (ValueError, KeyError, TypeError) as e:
        raise Unreadable(f"PR #{number}: {e!r}") from e
    if not isinstance(title, str) or not isinstance(body, str) or not title:
        raise Unreadable(f"PR #{number}: no title")
    return title, body


def sha(env, name):
    value = env.get(name, "")
    if not SHA.fullmatch(value):
        raise Unreadable(f"{name} is not a commit: {value!r}")
    return value


def ci(env):
    event = env.get("EVENT")
    if event == "pull_request":
        revs = f"{sha(env, 'BASE')}..{sha(env, 'HEAD')}"
        strict = env.get("HEAD_REPO") == env["REPO"]
        title, body = live_pr(env["REPO"], env["PR"])
        problems = [f"PR title: {p}" for p in message_problems(title)]
        problems += [f"PR body: {p}" for p in text_problems(body)]
    elif event == "push":
        before, after = sha(env, "BEFORE"), sha(env, "AFTER")
        # all zeros: the push created the branch, so all of its history is new
        revs = after if set(before) == {"0"} else f"{before}..{after}"
        strict, problems = False, []
    else:
        raise Unreadable(f"no rule for the event {event!r}")
    count, found = commit_problems(revs, strict)
    print(f"{event}: {count} commit(s) in {revs}")
    return problems + found


def main(argv, env):
    try:
        if argv == ["ci"]:
            problems = ci(env)
        elif len(argv) == 2 and argv[0] == "range":
            count, problems = commit_problems(argv[1], strict=True)
            print(f"{count} commit(s) in {argv[1]}")
        elif argv == ["message"]:
            message = sys.stdin.buffer.read().decode()
            if not message.strip():
                raise Unreadable("the message is empty")
            problems = message_problems(message)
        else:
            print(__doc__, file=sys.stderr)
            return 2
    except (Unreadable, KeyError, UnicodeDecodeError) as e:
        print(f"::error::attribution metadata unreadable, so the check fails: {str(e).strip()}")
        return 2
    for p in problems:
        print(f"::error::{p}")
    print("FAILED" if problems else "clean: no AI attribution")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:], os.environ))
