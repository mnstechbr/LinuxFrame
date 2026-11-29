use crate::{invalid, Result};
use serde::Serialize;
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet}, fs::File, io::BufReader, path::Path};

type Key = (String, String);
pub type Totals = BTreeMap<Key, u128>;

fn count(totals: &mut Totals, category: Option<&str>, row: &Value) -> Result<()> {
    let item = row.get("item").and_then(Value::as_str);
    let quantity = row.get("quantidade").and_then(Value::as_u64);
    let (Some(category), Some(item), Some(quantity)) = (category, item, quantity) else {
        return Err(invalid("Cada item precisa de categoria, ID interno e quantidade inteira.").into());
    };
    *totals.entry((category.to_owned(), item.trim_start_matches('/').to_owned())).or_default() += u128::from(quantity);
    Ok(())
}

pub fn read_totals(path: &Path) -> Result<Totals> {
    let document: Value = serde_json::from_reader(BufReader::new(File::open(path)?))?;
    let mut totals = BTreeMap::new();
    if let Some(rows) = document.as_array() {
        for row in rows {
            count(&mut totals, row.get("categoria").and_then(Value::as_str), row)?;
        }
        return Ok(totals);
    }
    let (Some(groups), Some(coverage)) = (document["categorias"].as_object(), document["cobertura"].as_object()) else {
        return Err(invalid("O snapshot precisa das seções categorias e cobertura.").into());
    };
    for (category, info) in coverage {
        if !info.is_object() {
            return Err(invalid("Metadados de cobertura inválidos.").into());
        }
        if info["classificacao"].as_str() != Some("inventario") {
            continue;
        }
        let rows = groups.get(category).and_then(Value::as_array)
            .filter(|rows| Some(rows.len() as u64) == info["registros_na_origem"].as_u64())
            .ok_or_else(|| invalid(format!("Categoria com cobertura incompleta: {category}")))?;
        for row in rows {
            count(&mut totals, Some(category), row)?;
        }
    }
    Ok(totals)
}

#[derive(Serialize)]
pub struct Difference<'a> {
    categoria: &'a str,
    item: &'a str,
    #[serde(rename = "extração")]
    extracted: Option<u128>,
    #[serde(rename = "referência")]
    reference: Option<u128>,
}

#[derive(Serialize)]
pub struct Report<'a> {
    #[serde(rename = "ids_extraídos")]
    extracted_ids: usize,
    #[serde(rename = "ids_referência")]
    reference_ids: usize,
    #[serde(rename = "diferenças")]
    pub differences: Vec<Difference<'a>>,
}

pub fn compare<'a>(extracted: &'a Totals, reference: &'a Totals) -> Report<'a> {
    let keys: BTreeSet<_> = extracted.keys().chain(reference.keys()).collect();
    let differences = keys.into_iter().filter_map(|key| {
        let actual = extracted.get(key).copied();
        let expected = reference.get(key).copied();
        (actual != expected).then_some(Difference {
            categoria: &key.0, item: &key.1, extracted: actual, reference: expected,
        })
    }).collect();
    Report { extracted_ids: extracted.len(), reference_ids: reference.len(), differences }
}
