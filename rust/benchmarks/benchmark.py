#!/usr/bin/env python3
"""Benchmark the Python and Rust inventory tools with local files and a running game."""

import argparse
import json
import math
import os
import platform
import queue
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path


def run_timed(command, allowed):
    started = time.perf_counter_ns()
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, status, usage = os.wait4(process.pid, 0)
    process.returncode = os.waitstatus_to_exitcode(status)
    if process.returncode not in allowed:
        raise RuntimeError(f"Falha {process.returncode} em {command[0]}")
    return {
        "tempo_ms": (time.perf_counter_ns() - started) / 1_000_000,
        "cpu_ms": (usage.ru_utime + usage.ru_stime) * 1000,
        "rss_max_kib": usage.ru_maxrss,
    }


def percentile(values, quantile):
    return sorted(values)[math.ceil(len(values) * quantile) - 1]


def summarize(samples):
    return {
        "execucoes": len(samples),
        **{
            field: {
                "mediana": round(statistics.median(values), 3),
                "p95": round(percentile(values, 0.95), 3),
            }
            for field, values in ((field, [sample[field] for sample in samples]) for field in samples[0])
        },
    }


def repeated(commands, allowed, rounds):
    for _ in range(3):
        for command in commands.values():
            run_timed(command, allowed)
    names = list(commands)
    samples = {name: [] for name in names}
    for index in range(rounds):
        order = names if index % 2 == 0 else names[::-1]
        for name in order:
            samples[name].append(run_timed(commands[name], allowed))
    return {name: summarize(results) for name, results in samples.items()}


def comparison_benchmark(args, commands):
    if args.snapshot is None or args.reference is None:
        raise ValueError("Informe --snapshot e --reference no modo compare.")
    summary = {}
    for case, reference in (("igual", args.snapshot), ("diferente", args.reference)):
        invocations = {name: [*command, str(args.snapshot), str(reference)] for name, command in commands.items()}
        results = {}
        for name, command in invocations.items():
            process = subprocess.run(command, capture_output=True, check=False)
            results[name] = process.returncode, json.loads(process.stdout)
        if results["python"] != results["rust"]:
            raise ValueError("As duas versões produziram resultados diferentes.")
        exit_code, report = results["rust"]
        if exit_code != (0 if case == "igual" else 1):
            raise ValueError(f"Os arquivos não correspondem ao caso {case}.")
        summary[case] = {
            "ids_snapshot": report["ids_extraídos"],
            "ids_referencia": report["ids_referência"],
            "diferencas": len(report["diferenças"]),
            "medicoes": repeated(invocations, {exit_code}, args.rounds),
        }
    return summary


def cpu_time(pid):
    return int(Path(f"/proc/{pid}/schedstat").read_text().split()[0])


def rss(pid):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1])
    raise RuntimeError(f"VmRSS indisponível para processo {pid}")


def listen(name, process, destination, events):
    for line in process.stdout:
        arrived = time.perf_counter_ns()
        if line.startswith("Monitorando"):
            events.put(("ready", name, arrived, None))
        if line.startswith("Inventário de referência") or line.startswith("Inventário atualizado"):
            try:
                snapshot = json.loads(destination.read_text())
            except (OSError, ValueError) as error:
                events.put(("error", name, arrived, str(error)))
                continue
            events.put(("snapshot", name, arrived, snapshot))


def shutdown(process):
    try:
        os.kill(process.pid, signal.SIGINT)
    except ProcessLookupError:
        pass
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline:
        pid, status, usage = os.wait4(process.pid, os.WNOHANG)
        if pid:
            process.returncode = os.waitstatus_to_exitcode(status)
            return usage
        time.sleep(0.025)
    os.kill(process.pid, signal.SIGKILL)
    _, status, usage = os.wait4(process.pid, 0)
    process.returncode = os.waitstatus_to_exitcode(status)
    return usage


def summarize_live(snapshots, idle):
    python, rust = snapshots["python"], snapshots["rust"]
    events = []
    for index, revision in enumerate(sorted(python.keys() & rust.keys()), 1):
        py_time, py_payload = python[revision]
        rs_time, rs_payload = rust[revision]
        py_payload = dict(py_payload)
        rs_payload = dict(rs_payload)
        py_delta = py_payload.pop("alteracoes", None)
        rs_delta = rs_payload.pop("alteracoes", None)
        different = sorted(key for key in py_payload.keys() | rs_payload.keys() if py_payload.get(key) != rs_payload.get(key))
        events.append({
            "ordem": index,
            "rust_menos_python_ms": round((rs_time - py_time) / 1_000_000, 3),
            "categorias_inventario": sum(info["classificacao"] == "inventario" for info in rs_payload["cobertura"].values()),
            "registros_inventario": sum(len(rows) for category, rows in rs_payload["categorias"].items()
                                         if rs_payload["cobertura"][category]["classificacao"] == "inventario"),
            "secoes_diferentes": different,
            "alteracoes_iguais": py_delta == rs_delta,
            "variacoes": len(rs_delta["itens"]) if rs_delta is not None else None,
        })
    return {
        "sincronizacoes_python": len(python),
        "sincronizacoes_rust": len(rust),
        "sincronizacoes_em_comum": len(events),
        "resultados": events,
        "monitoramento_em_espera": idle,
    }


def live_benchmark(args, commands):
    events = queue.Queue()
    snapshots = {name: {} for name in commands}
    ready = set()
    with tempfile.TemporaryDirectory(dir=args.output.parent) as folder:
        processes = {}
        started = {}
        ended = {}
        try:
            for name, command in commands.items():
                destination = Path(folder, f"{name}.json")
                started[name] = time.perf_counter_ns()
                process = subprocess.Popen([*command, "--watch", "--output", str(destination)],
                                           text=True, stdout=subprocess.PIPE)
                processes[name] = process
                threading.Thread(target=listen, args=(name, process, destination, events), daemon=True).start()
            deadline = time.monotonic() + 15
            while len(ready) < len(commands):
                kind, name, _, detail = events.get(timeout=max(0.1, deadline - time.monotonic()))
                if kind == "ready":
                    ready.add(name)
                elif kind == "error":
                    raise RuntimeError(detail)
            # Measure both readers in the same idle period while the Warframe is open.
            beginning = {name: cpu_time(process.pid) for name, process in processes.items()}
            start = time.perf_counter_ns()
            time.sleep(args.idle_seconds)
            duration = time.perf_counter_ns() - start
            idle = {}
            for name, process in processes.items():
                cpu = cpu_time(process.pid) - beginning[name]
                idle[name] = {"janela_s": round(duration / 1e9, 3), "cpu_ms": round(cpu / 1e6, 3),
                              "cpu_percentual": round(100 * cpu / duration, 3), "rss_kib": rss(process.pid)}
            activated = time.perf_counter_ns()
            print("CAPTURA_PRONTA", flush=True)
            deadline = time.monotonic() + args.live_timeout
            first_shared = None
            while time.monotonic() < deadline:
                try:
                    kind, name, timestamp, payload = events.get(timeout=0.5)
                except queue.Empty:
                    kind = None
                if kind == "error":
                    raise RuntimeError(payload)
                if kind == "snapshot" and timestamp >= activated:
                    snapshots[name].setdefault(payload["sincronizacao"], (timestamp, payload))
                    print(f"Sincronização observada em {name}.", flush=True)
                shared = len(snapshots["python"].keys() & snapshots["rust"].keys())
                if shared >= 2:
                    break
                if shared and first_shared is None:
                    first_shared = time.monotonic()
                if first_shared and time.monotonic() - first_shared >= 28:
                    break
            result = summarize_live(snapshots, idle)
        finally:
            for name, process in processes.items():
                usage = shutdown(process)
                elapsed = (time.perf_counter_ns() - started[name]) / 1e9
                ended[name] = {"tempo_s": round(elapsed, 3), "cpu_ms": round((usage.ru_utime + usage.ru_stime) * 1000, 3),
                               "rss_max_kib": usage.ru_maxrss}
                process.stdout.close()
        result["monitoramento_total"] = ended
        return result


def main():
    root = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("compare", "probe", "live"))
    parser.add_argument("--snapshot", type=Path)
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--python-dir", type=Path, default=root.parent / "scripts")
    parser.add_argument("--rust-dir", type=Path, default=root / "target" / "release")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rounds", type=int, default=30)
    parser.add_argument("--idle-seconds", type=float, default=12)
    parser.add_argument("--live-timeout", type=float, default=95)
    args = parser.parse_args()
    if args.rounds < 1 or args.idle_seconds <= 0 or args.live_timeout <= 0:
        parser.error("As durações e a contagem precisam ser positivas.")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    capture = {
        "python": [sys.executable, "-u", str(args.python_dir / "warframe-inventory-linux.py")],
        "rust": [str(args.rust_dir / "warframe-inventory-linux")],
    }
    compare = {
        "python": [sys.executable, str(args.python_dir / "compare_warframe_inventory.py")],
        "rust": [str(args.rust_dir / "compare-warframe-inventory")],
    }
    if args.mode == "compare":
        measurements = comparison_benchmark(args, compare)
    elif args.mode == "probe":
        commands = {name: [*command, "--probe"] for name, command in capture.items()}
        counts = {name: subprocess.check_output(command, text=True).strip() for name, command in commands.items()}
        measurements = {"filas_detectadas": counts, "medicoes": repeated(commands, {0}, args.rounds)}
    else:
        measurements = live_benchmark(args, capture)
    result = {
        "modo": args.mode,
        "kernel": platform.release(),
        "arquitetura": platform.machine(),
        "python": platform.python_version(),
        "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "medicoes": measurements,
    }
    args.output.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"Medições salvas em {args.output}", flush=True)


if __name__ == "__main__":
    main()
