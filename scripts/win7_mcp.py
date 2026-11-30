#!/usr/bin/env python3
"""Minimal JSON-RPC client for win7-guest-mcp inside CajaRapida-Win7.

The guest agent listens on 127.0.0.1:18765 (VirtualBox port forwarding).
Every tool call is a POST to /mcp; text content is printed to stdout and an
image content block is saved with --out.

Usage:
    python win7_mcp.py health
    python win7_mcp.py exec '{"command": "ver"}' --out cap.png
    python win7_mcp.py screenshot --out cap.png
"""

import argparse
import base64
import json
import os
import sys
import urllib.request

TOOLS = {
    "health": "win7_health",
    "screenshot": "win7_screenshot",
    "windows": "win7_list_windows",
    "click": "win7_click",
    "type": "win7_type",
    "key": "win7_key",
    "launch": "win7_launch",
    "exec": "win7_exec",
    "read": "win7_read_file",
}


def call(host, port, tool, arguments, timeout):
    payload = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": tool, "arguments": arguments},
    }
    url = "http://{}:{}/mcp".format(host, port)
    request = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        body = json.loads(response.read().decode("utf-8", errors="replace"))
    if "error" in body:
        raise RuntimeError(str(body["error"]))
    result = body.get("result", {})
    if result.get("isError"):
        raise RuntimeError("tool error: {}".format(result.get("content")))
    return result.get("content", [])


def main():
    # The guest answers in the console code page; a character outside it must not crash the
    # client with UnicodeEncodeError right when it is reporting a real result.
    try:
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    except (AttributeError, OSError):
        pass
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tool", help="tool name (health, screenshot, launch, exec, ...)")
    parser.add_argument("args", nargs="?", default="{}", help="JSON object with tool arguments")
    parser.add_argument(
        "--args-file",
        help="read the JSON object from this file instead of argv: PowerShell mangles quotes",
    )
    parser.add_argument("--host", default=os.environ.get("WIN7_MCP_HOST", "127.0.0.1"))
    parser.add_argument("--port", type=int, default=int(os.environ.get("WIN7_MCP_PORT", "18765")))
    parser.add_argument("--timeout", type=float, default=15.0)
    parser.add_argument("--out", help="save the image content block to this PNG path")
    options = parser.parse_args()

    try:
        # utf-8-sig: PowerShell's Set-Content writes a BOM and json rejects it.
        raw = open(options.args_file, encoding="utf-8-sig").read() if options.args_file else options.args
        arguments = json.loads(raw)
    except json.JSONDecodeError as error:
        parser.error("args must be a JSON object: {}".format(error))
    if not isinstance(arguments, dict):
        parser.error("args must be a JSON object")

    tool = TOOLS.get(options.tool, options.tool)

    try:
        content = call(options.host, options.port, tool, arguments, options.timeout)
    except Exception as error:  # noqa: BLE001 - CLI must report any transport error
        print("win7_mcp: {}".format(error), file=sys.stderr)
        return 2

    saved = False
    for block in content:
        if not isinstance(block, dict):
            continue
        if block.get("type") == "image":
            data = block.get("data", "")
            if options.out and not saved:
                with open(options.out, "wb") as handle:
                    handle.write(base64.b64decode(data))
                print(options.out)
                saved = True
        elif block.get("type") == "text":
            print(block.get("text", ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
