#!/usr/bin/env python3
"""Puente stdio -> HTTP para win7-guest-mcp.

Cada línea JSON que llega por stdin se envía como petición POST a
``http://127.0.0.1:18765/mcp``. La respuesta se escribe como una sola línea en
stdout. Las notificaciones (mensajes sin ``id``) no producen salida.

Uso típico en un cliente MCP stdio (Antigravity, OpenCode):

    python mcp_stdio_bridge.py --port 18765
"""

import argparse
import json
import os
import sys
import urllib.error
import urllib.request


def write_line(text: str) -> None:
    """Escribe una línea JSON y fuerza el vaciado del búfer."""
    sys.stdout.write(text.strip() + "\n")
    sys.stdout.flush()


def main() -> int:
    parser = argparse.ArgumentParser(description="Puente stdio -> HTTP para win7-guest-mcp")
    parser.add_argument(
        "--host",
        default=os.environ.get("WIN7_MCP_HOST", "127.0.0.1"),
        help="host del servidor (predeterminado: 127.0.0.1)",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=int(os.environ.get("WIN7_MCP_PORT", "18765")),
        help="puerto del servidor (predeterminado: 18765)",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=120.0,
        help="tiempo de espera HTTP en segundos (predeterminado: 120)",
    )
    options = parser.parse_args()
    url = "http://{}:{}/mcp".format(options.host, options.port)

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue

        try:
            message = json.loads(line)
        except json.JSONDecodeError as error:
            write_line(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": None,
                        "error": {"code": -32700, "message": str(error)},
                    },
                    ensure_ascii=False,
                )
            )
            continue

        if not isinstance(message, dict):
            write_line(
                json.dumps(
                    {
                        "jsonrpc": "2.0",
                        "id": None,
                        "error": {"code": -32600, "message": "la petición debe ser un objeto"},
                    },
                    ensure_ascii=False,
                )
            )
            continue

        identifier = message.get("id")
        notification = "id" not in message or identifier is None
        request = urllib.request.Request(
            url,
            data=line.encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )

        try:
            with urllib.request.urlopen(request, timeout=options.timeout) as response:
                body = response.read()
        except urllib.error.HTTPError as error:
            body = error.read()
        except Exception as error:  # noqa: BLE001 - el puente debe sobrevivir a cortes de red
            if not notification:
                write_line(
                    json.dumps(
                        {
                            "jsonrpc": "2.0",
                            "id": identifier,
                            "error": {"code": -32000, "message": str(error)},
                        },
                        ensure_ascii=False,
                    )
                )
            continue

        if body and not notification:
            write_line(body.decode("utf-8", errors="replace"))

    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except BrokenPipeError:
        sys.exit(0)
