#!/usr/bin/env python3
"""A scripted agent for the live probe: connects to a running window's socket the way
`sf-mcp --attach` does, says the key, speaks MCP, and runs the calls it is given.

    agent.py <run-dir> '[["rule_add", {...}], ["param_set", {...}]]'

Prints one JSON line per call with the times it started and was answered (milliseconds since the
epoch, the same clock the window prints), whether it worked and, if not, the error's code.
"""
import json
import socket
import sys
import time


def now_ms():
    return int(time.time() * 1000)


def main():
    run_dir, calls = sys.argv[1], json.loads(sys.argv[2])
    key = open(run_dir + "/session.key").read().strip()
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(120)
    s.connect(run_dir + "/session.sock")
    f = s.makefile("rw", buffering=1)
    f.write("KEY %s\n" % key)
    answer = f.readline().strip()
    if answer != "OK":
        print(json.dumps({"event": "denied", "answer": answer}))
        sys.exit(1)
    n = [0]

    def request(method, params):
        n[0] += 1
        f.write(json.dumps({"jsonrpc": "2.0", "id": n[0], "method": method, "params": params}) + "\n")
        while True:
            line = f.readline()
            if not line:
                return None
            v = json.loads(line)
            if v.get("id") == n[0]:
                return v

    request("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "probe-agent", "version": "0"}})
    f.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
    for tool, args in calls:
        started = now_ms()
        v = request("tools/call", {"name": tool, "arguments": args})
        replied = now_ms()
        if v is None:
            print(json.dumps({"event": "closed", "tool": tool, "started_ms": started, "replied_ms": replied}), flush=True)
            return
        r = v["result"]["structuredContent"]
        out = {"event": "reply", "tool": tool, "started_ms": started, "replied_ms": replied, "ok": r.get("ok")}
        if not r.get("ok"):
            out["code"] = r["error"]["code"]
        print(json.dumps(out), flush=True)
        if args.get("_pause"):
            time.sleep(args["_pause"])


if __name__ == "__main__":
    main()
