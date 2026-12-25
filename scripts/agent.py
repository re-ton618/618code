#!/usr/bin/env python3
"""An agent for the app that scripts/headless.sh runs, kept to the model for tests.

agent.py NAME PROGRAM ARGS... runs PROGRAM as it would run by itself: the omp or pi that NAME says. It
is a real one, costs the owner money and sends away what it is told. So what a model would answer gets
to it only while its model is the one for tests, or one of a provider called `here`, which stands in
for a real one on this computer. Else it ends and says why. What only asks, sets or ends something
goes through with any model. With none named it gets the one for tests, and not its own.
"""

import json
import os
import select
import sys

MODEL = "accounts/fireworks/routers/deepseek-v4p1-flash-1214-ultrafast"
PROVIDER = {"omp": "fireworks-ultra", "pi": "fireworks"}
# How the types of the lines begin that no model answers.
FREE = (
    "abort", "btw_cancel", "cancel_", "clear_", "dictation_", "extension_ui_", "get_",
    "negotiate_", "remove_", "set_",
)  # fmt: skip


def is_for_tests(model):
    provider, _, name = model.partition("/")
    return provider == "here" or (provider in PROVIDER.values() and name == MODEL)


def pass_on(model, to):
    """Hands on each line the app writes, until it ends, the agent does or one may not get there."""
    poll = select.poll()
    poll.register(0, select.POLLIN)
    # Only to be told that nobody reads there any more.
    poll.register(to, 0)
    rest = b""
    while all(at != to for at, _ in poll.poll()):
        more = os.read(0, 1 << 16)
        if not more:
            return
        *lines, rest = (rest + more).split(b"\n")
        for line in lines:
            said = json.loads(line)
            if said["type"] == "set_model":
                model = f"{said['provider']}/{said['modelId']}"
            elif not is_for_tests(model) and not said["type"].startswith(FREE):
                sys.exit(f"scripts/agent.py: tests may not use {model}, only the model for tests or a stand-in")
            left = memoryview(line + b"\n")
            while left:
                left = left[os.write(to, left) :]


def main(name, program, *args):
    if "--mode" not in args:
        os.execv(program, [program, *args])
    if "--model" not in args:
        args += ("--model", f"{PROVIDER[name]}/{MODEL}")
    model = args[args.index("--model") + 1]
    if name == "omp":
        # Its subagents may be given these.
        args += ("--smol", model, "--slow", model, "--plan", model)
    at, to = os.pipe()
    if os.fork():
        # The agent is the process that the app started, and ends as it would.
        os.dup2(at, 0)
        os.execv(program, [program, *args])
    os.close(at)
    # The app waits for the end of what the agent says.
    os.dup2(2, 1)
    try:
        pass_on(model, to)
    except BrokenPipeError:
        pass


main(*sys.argv[1:])
