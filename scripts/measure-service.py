#!/usr/bin/env python3
"""What the background service costs while nothing happens (#478): processor time, wakeups and memory
with many torrents, paused or seeding with no peers, and with what a client watches.

    scripts/measure-service.py BIN_DIR [--torrents 0,15,200,1000] [--states paused,seeding]
                               [--watchers none,cli,gui] [--seconds 30] [--json OUT] [--strace]

BIN_DIR has `phantom-service`, a release build: `cargo build --release --workspace --bin phantom-service`.

It makes its own torrents (a folder of three files, 35 KB, private, with no tracker) and runs the service
on folders of its own in a new temp dir, deleted at the end. Nothing leaves this machine: on Linux the
service runs in a network namespace with only a loopback (`bwrap`); on macOS a sandbox refuses anything
sent elsewhere, and a small library has it listen on the loopback alone, so the firewall asks nothing.
UPnP is off. DHT runs as in a real install, but reaches nobody: its few packets a minute aren't measured.

The service stops 10 s after its last client goes, so every state has one connection open that asks for
nothing ("none"). "cli" is `phantom watch`: subscribed, watching no torrent. "gui" watches one, as the
app with a torrent selected.

Linux: wakeups are voluntary context switches, summed over the threads there at the end (those of a thread
that came and went, a look at a torrent's files say, aren't counted). macOS: the kernel's own count
of the times a timer or an interrupt woke the process (`proc_pid_rusage`); --json also has those that woke an
idle processor, which is what Activity Monitor shows, and the instructions it ran, which depend far less on what
else the machine does than processor time.
"""

import argparse
import collections
import ctypes
import hashlib
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

MAC = sys.platform == "darwin"
PIECE = 16384
SIZES = [10_000, 20_000, 5_000]

# Every address the service binds becomes the loopback's.
LOOPBACK = r"""
#include <netinet/in.h>
#include <string.h>
#include <sys/socket.h>
static int bound(int s, const struct sockaddr *a, socklen_t n) {
    struct sockaddr_storage to;
    if (!a || n > sizeof to) return bind(s, a, n);
    memcpy(&to, a, n);
    if (a->sa_family == AF_INET) ((struct sockaddr_in *)&to)->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (a->sa_family == AF_INET6) ((struct sockaddr_in6 *)&to)->sin6_addr = in6addr_loopback;
    return bind(s, (struct sockaddr *)&to, n);
}
__attribute__((used, section("__DATA,__interpose"))) static struct { void *with, *what; } pair = {(void *)bound, (void *)bind};
"""
SANDBOX = '(version 1)(allow default)(deny network-outbound (remote ip))(allow network-outbound (remote ip "localhost:*"))'


def bencode(x):
    if isinstance(x, int):
        return b"i%de" % x
    if isinstance(x, str):
        x = x.encode()
    if isinstance(x, bytes):
        return b"%d:%s" % (len(x), x)
    if isinstance(x, list):
        return b"l" + b"".join(map(bencode, x)) + b"e"
    return b"d" + b"".join(bencode(k) + bencode(v) for k, v in sorted(x.items())) + b"e"


def make_torrent(downloads, n):
    """Torrent `n`'s files, whole on disk, and its .torrent."""
    name = f"torrent-{n:04}"
    (downloads / name).mkdir()
    data = b"".join(hashlib.shake_128(f"{n}/{i}".encode()).digest(size) for i, size in enumerate(SIZES))
    at, files = 0, []
    for i, size in enumerate(SIZES):
        (downloads / name / f"file-{i}.bin").write_bytes(data[at : at + size])
        files.append({"length": size, "path": [f"file-{i}.bin"]})
        at += size
    pieces = b"".join(hashlib.sha1(data[i : i + PIECE]).digest() for i in range(0, len(data), PIECE))
    return bencode({"info": {"name": name, "files": files, "piece length": PIECE, "pieces": pieces, "private": 1}})


class Connection:
    def __init__(self, path):
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(str(path))
        self.lines = self.socket.makefile("rb")

    def send(self, request):
        self.socket.sendall(json.dumps(request).encode() + b"\n")

    def ask(self, request):
        self.send(request)
        answer = json.loads(self.lines.readline())
        if answer["type"] in ("refused", "error"):
            sys.exit(f"{request['type']}: {answer}")
        return answer

    def close(self):
        self.lines.close()
        self.socket.close()


class Watcher:
    """A client that's subscribed: counts what it's sent."""

    def __init__(self, path, watching):
        self.connection = Connection(path)
        self.snapshots = self.bytes = 0
        self.connection.send({"type": "subscribe", "watching": watching})
        self.thread = threading.Thread(target=self.read, daemon=True)
        self.thread.start()

    def read(self):
        try:
            for line in self.connection.lines:
                self.snapshots += 1
                self.bytes += len(line)
        except (OSError, ValueError):
            pass

    def close(self):
        self.connection.socket.shutdown(socket.SHUT_RDWR)
        self.thread.join()
        self.connection.close()


class RusageV4(ctypes.Structure):
    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [
        (name, ctypes.c_uint64)
        for name in "user system idle_wakeups interrupts pageins wired resident footprint start exit "
        "child_user child_system child_idle child_interrupts child_pageins child_elapsed read written "
        "qos_default qos_maintenance qos_background qos_utility qos_legacy qos_initiated qos_interactive "
        "billed serviced logical_writes peak_footprint instructions cycles billed_energy serviced_energy "
        "peak_interval runnable".split()
    ]


class TaskInfo(ctypes.Structure):
    _fields_ = [(n, ctypes.c_uint64) for n in "virtual resident user system threads_user threads_system".split()] + [
        (n, ctypes.c_int32)
        for n in "policy faults pageins cow sent received mach_calls unix_calls switches threads running priority".split()
    ]


class Timebase(ctypes.Structure):
    _fields_ = [("numer", ctypes.c_uint32), ("denom", ctypes.c_uint32)]


def counters(pid):
    """What the process used so far."""
    if MAC:
        libc = ctypes.CDLL("/usr/lib/libSystem.dylib")
        usage, info, base = RusageV4(), TaskInfo(), Timebase()
        if libc.proc_pid_rusage(pid, 4, ctypes.byref(usage)) or libc.proc_pidinfo(pid, 4, ctypes.c_uint64(0), ctypes.byref(info), ctypes.sizeof(info)) <= 0:
            sys.exit("the service is gone")
        libc.mach_timebase_info(ctypes.byref(base))
        return {
            "cpu": (usage.user + usage.system) * base.numer / base.denom / 1e9,
            "wakeups": usage.interrupts,
            "idle_wakeups": usage.idle_wakeups,
            "instructions": usage.instructions,
            "switches": info.switches,
            "syscalls": info.unix_calls,
            "written": usage.written,
            "memory": usage.footprint,
            "threads": info.threads,
        }
    ticks = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    by_thread = collections.Counter()
    tasks = list(Path(f"/proc/{pid}/task").iterdir())
    for task in tasks:
        try:
            status = (task / "status").read_text()
        except OSError:
            continue
        name = re.search(r"Name:\s*(.*)", status)[1]
        by_thread[name] += int(re.search(r"\nvoluntary_ctxt_switches:\s*(\d+)", status)[1])
    rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
    return {
        # In ticks of 10 ms, threads that ended included.
        "cpu": (int(ticks[11]) + int(ticks[12])) / os.sysconf("SC_CLK_TCK"),
        "wakeups": sum(by_thread.values()),
        "written": int(re.search(r"\nwrite_bytes: (\d+)", Path(f"/proc/{pid}/io").read_text())[1]),
        "memory": int(re.search(r"\nPss:\s*(\d+)", rollup)[1]) * 1024,
        "threads": len(tasks),
        "by_thread": by_thread,
    }


class Service:
    def __init__(self, binary, root, strace=None, log="info,librqbit=warn,librqbit_upnp=debug,librqbit_dht=warn"):
        self.data, self.downloads = root / "d", root / "f"
        self.data.mkdir()
        self.downloads.mkdir()
        # No port mapped at the router.
        (self.data / "settings.json").write_text('{"upnp": false}')
        env = {k: v for k, v in os.environ.items() if k in ("HOME", "PATH", "TMPDIR", "LANG")}
        env |= {"PHANTOM_DATA_DIR": str(self.data), "PHANTOM_DOWNLOAD_DIR": str(self.downloads), "RUST_LOG": log}
        command = [str(binary)]
        if MAC:
            (root / "loopback.c").write_text(LOOPBACK)
            library = root / "loopback.dylib"
            subprocess.run(["cc", "-dynamiclib", "-o", library, root / "loopback.c"], check=True)
            # macOS drops DYLD_* from what its own programs start, so Python sets it, inside the sandbox.
            command = ["/usr/bin/sandbox-exec", "-p", SANDBOX, sys.executable, "-c",
                       "import os,sys; os.environ['DYLD_INSERT_LIBRARIES']=sys.argv[1]; os.execv(sys.argv[2], sys.argv[2:])",
                       str(library), str(binary)]
        else:
            if strace:
                command = ["strace", "-f", "-ttt", "-s", "200", "-o", str(strace), *command]
            command = ["bwrap", "--unshare-net", "--dev-bind", "/", "/", "--die-with-parent", *command]
        self.log = open(root / "log", "wb")
        self.process = subprocess.Popen(command, env=env, stdout=self.log, stderr=self.log, start_new_session=True)
        self.socket = self.data / "service.sock"
        until = time.time() + 30
        while True:
            try:
                self.control = Connection(self.socket)
                break
            except OSError:
                if time.time() > until or self.process.poll() is not None:
                    sys.exit("the service didn't start:\n" + (root / "log").read_text())
                time.sleep(0.05)
        self.control.ask({"type": "hello"})
        self.pid = int(re.search(rb"pid=(\d+)", (root / "log").read_bytes())[1]) if MAC else self.inner_pid(binary)

    def inner_pid(self, binary):
        for proc in Path("/proc").glob("[0-9]*"):
            try:
                if os.readlink(proc / "exe") == str(binary) and str(self.data).encode() in (proc / "environ").read_bytes():
                    return int(proc.name)
            except OSError:
                pass
        sys.exit("no process of the service")

    def torrents(self):
        """The list now, on a connection of its own."""
        connection = Connection(self.socket)
        snapshot = connection.ask({"type": "subscribe", "watching": []})
        connection.close()
        return snapshot["torrents"]

    def settle(self, status, count):
        """Until every torrent is `status`, and then a while for what follows it (the DHT's start, notes)."""
        until = time.time() + 300
        while True:
            seen = collections.Counter(json.dumps(t["status"]) for t in self.torrents())
            if sum(n for s, n in seen.items() if status in s) == count:
                break
            if time.time() > until:
                sys.exit(f"not all {count} are {status}: {seen}")
            time.sleep(0.5)
        time.sleep(12)

    def add(self, n):
        source = {"torrent_file": list(make_torrent(self.downloads, n))}
        self.control.ask({"type": "add", "source": source, "paused": False, "destination": str(self.downloads)})

    def command(self, command):
        ids = [t["id"] for t in self.torrents()]
        failed = self.control.ask({"type": "torrents", "ids": ids, "command": {"command": command}})["failed"]
        if failed:
            sys.exit(f"{command}: {failed[:3]}")

    def stop(self):
        try:
            os.kill(self.pid, signal.SIGTERM)
        except OSError:
            pass
        try:
            self.process.wait(30)
        except subprocess.TimeoutExpired:
            os.killpg(self.process.pid, signal.SIGKILL)
        self.log.close()


def measure(service, watcher, seconds):
    ids = [t["id"] for t in service.torrents()]
    watch = {"none": None, "cli": [], "gui": ids[:1]}[watcher]
    client = Watcher(service.socket, watch) if watch is not None else None
    time.sleep(3)
    sent = (client.snapshots, client.bytes) if client else (0, 0)
    before, began = counters(service.pid), time.monotonic()
    time.sleep(seconds)
    after, took = counters(service.pid), time.monotonic() - began
    row = {
        "cpu_percent": (after["cpu"] - before["cpu"]) / took * 100,
        "memory_mb": after["memory"] / 1e6,
        "threads": after["threads"],
    }
    for name in ("wakeups", "idle_wakeups", "instructions", "switches", "syscalls", "written"):
        if name in after:
            row[name + "_per_s"] = (after[name] - before[name]) / took
    if "by_thread" in after:
        rates = {k: (v - before["by_thread"][k]) / took for k, v in after["by_thread"].items()}
        row["by_thread"] = {k: round(v, 1) for k, v in sorted(rates.items(), key=lambda kv: -kv[1]) if v >= 0.05}
    if client:
        row["snapshots_per_s"] = (client.snapshots - sent[0]) / took
        row["sent_kb_per_s"] = (client.bytes - sent[1]) / took / 1000
        client.close()
    return row


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("bin_dir", type=Path)
    parser.add_argument("--torrents", default="0,15,200,1000")
    parser.add_argument("--states", default="paused,seeding")
    parser.add_argument("--watchers", default="none,cli,gui")
    parser.add_argument("--seconds", type=float, default=30)
    parser.add_argument("--json", type=Path, help="also write the rows here, one JSON object a line")
    parser.add_argument("--strace", type=Path, help="Linux: trace the service into this file (its figures are then worth nothing)")
    parser.add_argument("--hold", help="run this shell command in each state too, with PID and STATE set (a profiler, say)")
    args = parser.parse_args()
    binary = (args.bin_dir / "phantom-service").resolve()
    states = args.states.split(",")
    print(f"{'torrents':>8} {'state':8} {'watcher':7} {'CPU %':>7} {'wakeups/s':>9} {'memory MB':>9} {'threads':>7} {'written KB/s':>12} {'snapshots/s':>11} {'sent KB/s':>9}")
    for count in map(int, args.torrents.split(",")):
        root = Path(tempfile.mkdtemp(prefix="ps-")).resolve()
        service = Service(binary, root, args.strace)
        try:
            for n in range(count):
                service.add(n)
            for state in sorted(states, key="seeding paused".split().index) if count else ["-"]:
                if state == "paused":
                    service.command("pause")
                service.settle({"seeding": "seeding", "paused": "done", "-": "-"}[state], count)
                for watcher in args.watchers.split(","):
                    row = measure(service, watcher, args.seconds)
                    print(
                        f"{count:8} {state:8} {watcher:7} {row['cpu_percent']:7.2f} {row['wakeups_per_s']:9.1f} {row['memory_mb']:9.1f}"
                        f" {row['threads']:7} {row['written_per_s'] / 1000:12.1f} {row.get('snapshots_per_s', 0):11.2f} {row.get('sent_kb_per_s', 0):9.1f}",
                        flush=True,
                    )
                    if args.json:
                        with args.json.open("a") as out:
                            out.write(json.dumps({"torrents": count, "state": state, "watcher": watcher, **row}) + "\n")
                    if args.hold:
                        subprocess.run(args.hold, shell=True, env={**os.environ, "PID": str(service.pid), "STATE": f"{count}-{state}-{watcher}"})
        finally:
            service.stop()
            shutil.rmtree(root)


if __name__ == "__main__":
    main()