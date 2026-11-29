#!/usr/bin/env python3
"""Read a Warframe inventory response into a local, versioned JSON export."""

import argparse
import bisect
import gzip
import hashlib
import json
import os
import re
import struct
import sys
import tempfile
import time
from collections import Counter, deque
from dataclasses import dataclass
from pathlib import Path


SNAPSHOT_FIELDS = frozenset("""
    Created FusionPoints LastInventorySync LongGuns MiscItems Missions PlayerLevel
    PremiumCredits PremiumCreditsFree Recipes RegularCredits RewardSeed Suits
    TradesRemaining Upgrades XPInfo
""".split())
STACKS = frozenset("""
    Consumables CrewShipAmmo CrewShipRawSalvage FusionTreasures LevelKeys MiscItems RawUpgrades
    Recipes Resources ShipDecorations
""".split())
INDIVIDUAL = frozenset("""
    Boosters CrewMembers CrewShipHarnesses CrewShipSalvagedWeaponSkins
    CrewShipSalvagedWeapons CrewShipWeaponSkins CrewShipWeapons CrewShips DataKnives
    DrifterMelee Drones FlavourItems Horses Hoverboards KubrowPetPrints KubrowPets
    LongGuns MechSuits Melee MoaPets Motorcycles OperatorAmps OperatorSuits Scoops
    Pistols Sentinels SentinelWeapons Ships SpaceGuns SpaceMelee SpaceSuits Suits
    Upgrades WeaponSkins
""".split())
CONTEXT = frozenset("""
    Affiliations ChallengeProgress DeathMarks EchoesHexConquestActiveFrameVariants
    EmailItems EquippedEmotes EquippedGear EvolutionProgress FocusUpgrades
    InfestedFoundry.InvigorationSuitOfferings InfestedFoundry.Resources InventoryChanges
    LibraryAvailableDailyTaskInfo.EnemyTypes LoginMilestoneRewards LoreFragmentScans
    LotusCustomization.Skins MissionRewards Missions NewItems NodeIntrosCompleted
    OneTimePurchases PendingRecipes PersonalTechProjects QuestKeys RecentVendorPurchases
    SpecialItems SpectreLoadouts XPInfo
""".split())
ITEM = re.compile(r"/?(?:Lotus|Types|EE)/[^\s<>]{1,512}\Z")
OID = re.compile(r"[a-fA-F0-9]{24}\Z")
SAFE_ATTRIBUTES = ("XP", "Features", "Polarized", "UpgradeVer", "Sockets", "ExpiryDate")
MAX_BODY = 64 * 1024 * 1024
MIN_BODY = 4 * 1024
U64 = struct.Struct("<Q")
QUEUE = struct.Struct("<QQQQ")
FIELD_NAME = re.compile(r"[A-Za-z][A-Za-z_0-9]{0,63}\Z")


def oid(value):
    candidate = value.get("$oid") if isinstance(value, dict) else value
    return candidate.lower() if isinstance(candidate, str) and OID.fullmatch(candidate) else None


def account_snapshot(body):
    try:
        decoded = json.loads(body)
        if isinstance(decoded, dict) and isinstance(decoded.get("InventoryJson"), (dict, str)):
            decoded = decoded["InventoryJson"]
            if isinstance(decoded, str):
                decoded = json.loads(decoded)
    except (ValueError, UnicodeError, RecursionError):
        return None
    if not isinstance(decoded, dict) or not SNAPSHOT_FIELDS <= decoded.keys():
        return None
    if not oid(decoded["LastInventorySync"]):
        return None
    if not all(isinstance(decoded[key], list) for key in ("Suits", "LongGuns", "MiscItems", "Recipes", "Upgrades")):
        return None
    return decoded


def item_path(entry):
    if isinstance(entry, str):
        return entry if ITEM.fullmatch(entry) else None
    if isinstance(entry, dict):
        for key in ("ItemType", "PowersuitType", "Type"):
            value = entry.get(key)
            if isinstance(value, str) and ITEM.fullmatch(value):
                return value
    return None


def normalize_entry(category, entry):
    path = item_path(entry)
    if path is None:
        return None
    entry = entry if isinstance(entry, dict) else {}
    quantity = entry.get("ItemCount")
    instance = oid(entry.get("ItemId"))
    if "ItemCount" not in entry and (category in INDIVIDUAL or instance):
        quantity = 1
    if type(quantity) is not int or quantity < 0:
        quantity = None
    row = {"item": "/" + path.lstrip("/"), "quantidade": quantity}
    if instance:
        row["instancia"] = instance
    attrs = {key: entry[key] for key in SAFE_ATTRIBUTES if type(entry.get(key)) is int}
    if isinstance(entry.get("ModularParts"), list):
        attrs["ModularParts"] = [part for part in entry["ModularParts"] if isinstance(part, str) and ITEM.fullmatch(part)]
    fingerprint = entry.get("UpgradeFingerprint")
    if isinstance(fingerprint, str):
        try:
            fingerprint = json.loads(fingerprint)
        except ValueError:
            fingerprint = None
    if isinstance(fingerprint, dict) and type(fingerprint.get("lvl")) is int:
        attrs["Rank"] = fingerprint["lvl"]
    if attrs:
        row["atributos"] = attrs
    return row


def collection_class(category):
    if category in (STACKS | INDIVIDUAL):
        return "inventario"
    if category in CONTEXT:
        return "contexto"
    return "a_classificar"


def collections(value, prefix=()):
    for field, group in value.items():
        if not FIELD_NAME.fullmatch(field):
            continue
        name = ".".join((*prefix, field))
        if isinstance(group, dict):
            yield from collections(group, (*prefix, field))
        elif isinstance(group, list):
            classification = collection_class(name)
            has_items = any(item_path(entry) for entry in group)
            if not prefix or classification != "a_classificar" or has_items:
                yield name, group, classification, has_items


def export_inventory(snapshot, source):
    groups = {}
    coverage = {}
    unresolved = {}
    manifest = {}
    for category, entries, classification, has_items in collections(snapshot):
        manifest[category] = {
            "elementos": len(entries), "classificacao": classification, "tem_referencias_a_itens": has_items,
        }
        if classification != "inventario" and not has_items:
            continue
        normalized = []
        for index, entry in enumerate(entries):
            row = normalize_entry(category, entry)
            if row is not None:
                normalized.append(row)
            if classification == "contexto":
                continue
            if row is None:
                unresolved.setdefault(category, []).append({"indice": index, "motivo": "tipo desconhecido"})
            elif row["quantidade"] is None:
                unresolved.setdefault(category, []).append({"indice": index, "motivo": "quantidade ausente"})
        if classification == "a_classificar":
            unresolved.setdefault(category, []).append({"motivo": "categoria descoberta"})
        groups[category] = normalized
        coverage[category] = {
            "registros_na_origem": len(entries), "registros_exportados": len(normalized), "classificacao": classification,
        }
    return {
        "versao_do_formato": 1,
        "origem": source,
        "sincronizacao": oid(snapshot["LastInventorySync"]),
        "estado_do_documento": "snapshot_inteiro",
        "estado_da_cobertura": "revisao_necessaria" if unresolved else "todos_os_registros_detectados_convertidos",
        "categorias": groups,
        "cobertura": coverage,
        "colecoes_no_documento": manifest,
        "escopo_do_manifesto": "listas_raiz_e_colecoes_aninhadas_detectadas",
        "pendencias": unresolved,
    }


@dataclass(frozen=True)
class Region:
    start: int
    end: int
    flags: str
    path: str


class ProcessMemory:
    def __init__(self, process):
        self.process = process
        self.start_time = self.process_start_time()
        self.regions = []
        for line in (process / "maps").read_text().splitlines():
            fields = line.split(None, 5)
            addresses, flags = fields[:2]
            start, end = (int(address, 16) for address in addresses.split("-"))
            self.regions.append(Region(start, end, flags, fields[5] if len(fields) == 6 else ""))
        self.starts = [region.start for region in self.regions]
        self.file = (process / "mem").open("rb", buffering=0)

    def close(self):
        self.file.close()

    def process_start_time(self):
        fields = (self.process / "stat").read_text().rsplit(") ", 1)[-1].split()
        return fields[19]

    def alive(self):
        try:
            return self.process_start_time() == self.start_time
        except (OSError, IndexError):
            return False

    def read(self, address, size):
        if address <= 0 or address >= 1 << 47:
            return b""
        try:
            return os.pread(self.file.fileno(), size, address)
        except OSError:
            return b""

    def pointer(self, address):
        data = self.read(address, 8)
        return U64.unpack(data)[0] if len(data) == 8 else 0

    def in_heap(self, address):
        if address == 0 or address % 8:
            return False
        index = bisect.bisect_right(self.starts, address) - 1
        if index < 0:
            return False
        region = self.regions[index]
        return address < region.end and region.flags.startswith("rw") and (
            not region.path or region.path.startswith(("[heap]", "[anon:", "/memfd:"))
        )

    def image_data(self):
        image = next((region for region in self.regions if region.path.lower().endswith("/warframe.x64.exe")), None)
        if image is None:
            return
        header = self.read(image.start, 4096)
        if len(header) < 64 or header[:2] != b"MZ":
            return
        pe = struct.unpack_from("<I", header, 60)[0]
        if pe + 84 > len(header) or header[pe:pe + 4] != b"PE\0\0":
            return
        size = struct.unpack_from("<I", header, pe + 80)[0]
        for region in self.regions:
            if image.start <= region.start < image.start + size and region.flags.startswith("rw"):
                data = self.read(region.start, min(region.end, image.start + size) - region.start)
                if data:
                    yield region.start, data


def queue_at(data, offset):
    if offset + QUEUE.size > len(data):
        return None
    storage, blocks, front, count = QUEUE.unpack_from(data, offset)
    if storage and 0 < blocks <= 1 << 20 and blocks & (blocks - 1) == 0 and front < 2 * blocks and count <= 2 * blocks:
        return storage, blocks, front, count
    return None


def locate_readers(memory):
    result = {}
    checked = set()
    for base, data in memory.image_data():
        for index, (pointer,) in enumerate(U64.iter_unpack(data[:len(data) // 8 * 8])):
            if pointer in checked or not memory.in_heap(pointer):
                continue
            checked.add(pointer)
            header = memory.read(pointer, 192)
            if len(header) != 192:
                continue
            next_node, previous_node = struct.unpack_from("<QQ", header, 24)
            head = pointer + 24
            if not (next_node == previous_node == head or (
                memory.in_heap(next_node) and memory.in_heap(previous_node)
                and memory.pointer(next_node + 8) == head and memory.pointer(previous_node) == head
            )):
                continue
            offsets = []
            for offset in range(0, len(header) - QUEUE.size + 1, 8):
                value = queue_at(header, offset)
                if value is not None and memory.in_heap(value[0]):
                    offsets.append(offset)
            if len(offsets) >= 2:
                result[base + index * 8] = offsets
    return result


def body_candidates(memory, readers):
    for pointer_slot, offsets in readers.items():
        pointer = memory.pointer(pointer_slot)
        header = memory.read(pointer, 192)
        for offset in offsets:
            queue = queue_at(header, offset)
            if queue is None:
                continue
            base, blocks, front, count = queue
            for index in range(front, front + min(count, 64)):
                block = memory.pointer(base + ((index // 2) & (blocks - 1)) * 8)
                if not block:
                    continue
                entry = memory.pointer(block + (index % 2) * 8)
                data = memory.read(entry, 256)
                for start in range(0, len(data) - 15, 8):
                    if data[start + 15] != 255:
                        continue
                    address, size = struct.unpack_from("<QI", data, start)
                    size &= 0x0fff_ffff
                    # Short strings, including request URLs, are outside this reader.
                    if MIN_BODY <= size <= MAX_BODY and address and address % 8 == 0:
                        yield address, size


def find_process():
    for entry in sorted(Path("/proc").iterdir(), key=lambda path: path.name):
        if not entry.name.isdecimal():
            continue
        try:
            if entry.stat().st_uid == os.getuid() and (entry / "comm").read_text().strip().lower() in (
                "warframe.x64.ex", "warframe.x64.exe"
            ):
                return entry
        except (OSError, UnicodeError):
            continue
    return None


def inventory_events(memory, readers, seconds=None, diagnostics=False, *, newest_only=False):
    deadline = None if seconds is None else time.monotonic() + seconds
    observed = set()
    order = deque()
    counts = Counter()
    next_report = time.monotonic() + 15
    next_health_check = time.monotonic() + 1
    while deadline is None or time.monotonic() < deadline:
        now = time.monotonic()
        if now >= next_health_check:
            if not memory.alive():
                break
            next_health_check = now + 1
        accepted = []
        for address, size in body_candidates(memory, readers):
            counts["corpos_candidatos"] += 1
            signature = memory.read(address, 32)
            if not signature.startswith(b'{"'):
                continue
            body = memory.read(address, size)
            if len(body) != size or not body.rstrip().endswith(b"}"):
                continue
            counts["json_com_inicio_e_fim"] += 1
            # Search only for inventory-shaped response bodies.
            if b'"LastInventorySync"' not in body and b'"InventoryJson"' not in body:
                continue
            digest = hashlib.sha256(body).digest()
            if digest in observed:
                continue
            observed.add(digest)
            order.append(digest)
            if len(order) > 128:
                observed.remove(order.popleft())
            counts["json_com_campos_de_inventario"] += 1
            snapshot = account_snapshot(body)
            if snapshot is not None:
                accepted.append(snapshot)
        ordered = sorted(accepted, key=lambda snapshot: oid(snapshot["LastInventorySync"]))
        yield from ordered[-1:] if newest_only else ordered
        # A response buffer may exist for only one engine update.
        active = False
        for slot in readers:
            pointer = memory.pointer(slot)
            first = memory.pointer(pointer + 24) if pointer else 0
            if first and first != pointer + 24:
                active = True
                break
        if not active:
            time.sleep(0.001)
        if diagnostics and time.monotonic() >= next_report:
            print(f"Diagnóstico parcial: {dict(counts)}", file=sys.stderr, flush=True)
            next_report += 15
    if diagnostics:
        print(f"Diagnóstico da captura: {dict(counts)}", file=sys.stderr)


def capture(memory, readers, seconds, diagnostics=False):
    return next(inventory_events(memory, readers, seconds, diagnostics, newest_only=True), None)


def inventory_quantities(export):
    result = {}
    for category, info in export.get("cobertura", {}).items():
        if info.get("classificacao") != "inventario":
            continue
        rows = export["categorias"].get(category, [])
        if info.get("registros_na_origem") != len(rows) or any(row["quantidade"] is None for row in rows):
            continue
        totals = Counter()
        for row in rows:
            totals[row["item"]] += row["quantidade"]
        result[category] = totals
    return result


def inventory_changes(previous, current):
    before, after = inventory_quantities(previous), inventory_quantities(current)
    categories = sorted(before.keys() & after.keys())
    changes = []
    for category in categories:
        for item in sorted(before[category].keys() | after[category].keys()):
            old, new = before[category][item], after[category][item]
            if old != new:
                changes.append({
                    "categoria": category, "item": item,
                    "anterior": old, "atual": new, "variacao": new - old,
                })
    return {
        "sincronizacao_anterior": previous["sincronizacao"],
        "categorias_comparadas": categories,
        "itens": changes,
    }


def watch(destination, diagnostics=False):
    previous = None
    account = None
    latest_second = ""
    processed_this_second = set()
    while True:
        process = find_process()
        if process is None:
            time.sleep(1)
            continue
        try:
            memory = ProcessMemory(process)
        except FileNotFoundError:
            continue
        try:
            readers = locate_readers(memory)
            if not readers:
                time.sleep(1)
                continue
            print(f"Monitorando o Warframe (PID {process.name}).", flush=True)
            for snapshot in inventory_events(memory, readers, diagnostics=diagnostics):
                revision = oid(snapshot["LastInventorySync"])
                if revision[:8] < latest_second or revision in processed_this_second:
                    continue
                if revision[:8] > latest_second:
                    latest_second = revision[:8]
                    processed_this_second.clear()
                processed_this_second.add(revision)
                current_account = json.dumps(snapshot["Created"], sort_keys=True)
                result = export_inventory(snapshot, "warframe_linux_proton")
                if previous is not None and current_account == account:
                    result["alteracoes"] = inventory_changes(previous, result)
                else:
                    result["alteracoes"] = None
                write_json(destination, result)
                previous, account = result, current_account
                changes = result["alteracoes"]
                print("Inventário de referência salvo." if changes is None else
                      f"Inventário atualizado. Variações: {len(changes['itens'])}.", flush=True)
        finally:
            memory.close()


def write_json(destination, result):
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=destination.parent, delete=False) as stream:
        staged = Path(stream.name)
        try:
            json.dump(result, stream, ensure_ascii=False, indent=2)
            stream.write("\n")
            stream.flush()
            staged.replace(destination)
        finally:
            staged.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, help="Read an inventory JSON or JSON.GZ locally.")
    parser.add_argument("--output", type=Path, help="Destination for the inventory JSON.")
    parser.add_argument("--wait", type=float, default=75, help="Seconds to wait for a live inventory sync.")
    parser.add_argument("--probe", action="store_true", help="Detect the reader without capturing inventory.")
    parser.add_argument("--diagnostics", action="store_true", help="Print capture counts without contents.")
    parser.add_argument("--watch", action="store_true", help="Keep listening until stopped with Ctrl+C.")
    args = parser.parse_args()
    if not args.probe and args.output is None:
        parser.error("--output is required for an export.")
    if args.input and args.probe:
        parser.error("--probe applies only to the live process.")
    if args.watch and (args.input or args.probe):
        parser.error("--watch requires live capture.")
    if not 0 < args.wait <= 600:
        parser.error("--wait must be between 0 and 600 seconds.")
    try:
        if args.watch:
            print("Aguardando sincronizações do Warframe. Pressione Ctrl+C para encerrar.", flush=True)
            watch(args.output, args.diagnostics)
            return 0
        if args.input:
            opener = gzip.open if args.input.suffix == ".gz" else open
            with opener(args.input, "rb") as stream:
                data = stream.read(MAX_BODY + 1)
            snapshot = None if len(data) > MAX_BODY else account_snapshot(data)
            source = "arquivo_local"
        else:
            process = find_process()
            if process is None:
                print("Warframe não encontrado.", file=sys.stderr)
                return 2
            memory = ProcessMemory(process)
            try:
                readers = locate_readers(memory)
                print(f"Leitores da resposta de sincronização: {len(readers)}", flush=True)
                if args.probe:
                    return 0 if readers else 3
                snapshot = capture(memory, readers, args.wait, args.diagnostics) if readers else None
            finally:
                memory.close()
            source = "warframe_linux_proton"
    except KeyboardInterrupt:
        print("Captura encerrada.", file=sys.stderr)
        return 0
    except OSError as error:
        print(f"Leitura indisponível: {error.strerror}.", file=sys.stderr)
        return 3
    if snapshot is None:
        print("Nenhum documento integral de inventário foi validado.", file=sys.stderr)
        return 4
    result = export_inventory(snapshot, source)
    write_json(args.output, result)
    entries = sum(len(group) for group in result["categorias"].values())
    print(f"Snapshot validado. Categorias: {len(result['categorias'])}, registros: {entries}, revisão: {len(result['pendencias'])}.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
