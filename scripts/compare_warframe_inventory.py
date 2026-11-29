import argparse
import json
from collections import Counter
from pathlib import Path


def inventory_rows(document):
    if isinstance(document, list):
        for row in document:
            if not isinstance(row, dict):
                raise ValueError("Registro de item inválido.")
            yield row.get("categoria"), row
        return

    if not isinstance(document, dict):
        raise ValueError("Formato de inventário inválido.")
    groups, coverage = document.get("categorias"), document.get("cobertura")
    if not isinstance(groups, dict) or not isinstance(coverage, dict):
        raise ValueError("O snapshot precisa das seções categorias e cobertura.")
    for category, info in coverage.items():
        if not isinstance(info, dict):
            raise ValueError("Metadados de cobertura inválidos.")
        if info.get("classificacao") != "inventario":
            continue
        rows = groups.get(category)
        if not isinstance(rows, list) or info.get("registros_na_origem") != len(rows):
            raise ValueError(f"Categoria com cobertura incompleta: {category}")
        for row in rows:
            if not isinstance(row, dict):
                raise ValueError("Registro de item inválido.")
            yield category, row


def read_totals(path):
    document = json.loads(path.read_text(encoding="utf-8"))
    totals = Counter()
    for category, row in inventory_rows(document):
        item, quantity = row.get("item"), row.get("quantidade")
        if not isinstance(category, str) or not isinstance(item, str) or type(quantity) is not int or quantity < 0:
            raise ValueError("Cada item precisa de categoria, ID interno e quantidade inteira.")
        totals[category, item.lstrip("/")] += quantity
    return totals


def compare(extracted, reference):
    differences = []
    for category, item in sorted(extracted.keys() | reference.keys()):
        key = category, item
        actual, expected = extracted.get(key), reference.get(key)
        if actual != expected:
            differences.append({
                "categoria": category,
                "item": item,
                "extração": actual,
                "referência": expected,
            })
    return differences


def main():
    parser = argparse.ArgumentParser(description="Compara IDs e quantidades de dois inventários.")
    parser.add_argument("extraction", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    try:
        actual = read_totals(args.extraction)
        expected = read_totals(args.reference)
    except (OSError, ValueError) as error:
        parser.exit(2, str(error) + "\n")
    differences = compare(actual, expected)
    print(json.dumps({"ids_extraídos": len(actual), "ids_referência": len(expected), "diferenças": differences},
                     ensure_ascii=False, indent=2))
    return int(bool(differences))


if __name__ == "__main__":
    raise SystemExit(main())
