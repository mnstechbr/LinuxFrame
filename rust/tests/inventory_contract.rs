use linuxframe_inventory::{
    comparison::{compare, read_totals},
    inventory::{changes, Snapshot},
};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn fixture(revision: &str, amount: u64) -> Value {
    json!({
        "Created": {"$date": 1770000000000u64},
        "FusionPoints": 100, "LastInventorySync": {"$oid": revision},
        "LongGuns": [], "MiscItems": [{"ItemType": "/Lotus/Items/Rubedo", "ItemCount": amount}],
        "Missions": [], "PlayerLevel": 10, "PremiumCredits": 1, "PremiumCreditsFree": 0,
        "Recipes": [], "RegularCredits": 50, "RewardSeed": 1,
        "Suits": [{"ItemType": "Lotus/Suits/A", "ItemId": {"$oid": "000000000000000000000001"}}],
        "TradesRemaining": 2, "Upgrades": [], "XPInfo": [{"ItemType": "/Lotus/Suits/Historical"}],
        "FutureCategory": [{"ItemType": "/Lotus/Items/Future", "ItemCount": 2}],
        "LevelKeys": [{"ItemType": "/Lotus/Items/UnknownQuantity"}]
    })
}

fn save(path: &Path, json: &Value) {
    fs::write(path, serde_json::to_vec(json).unwrap()).unwrap();
}

#[test]
fn accepts_wrapped_snapshot_and_exports_coverage() {
    let revision = "000000010000000000000001";
    let wrapped = json!({"InventoryJson": fixture(revision, 5).to_string()});
    let original = serde_json::to_vec(&wrapped).unwrap();
    let snapshot = Snapshot::parse(&original).unwrap();
    let export = serde_json::to_value(snapshot.export("teste")).unwrap();
    assert_eq!(export["sincronizacao"], revision);
    assert_eq!(export["moedas"], json!({"FusionPoints": 100, "PremiumCredits": 1, "PremiumCreditsFree": 0, "RegularCredits": 50}));
    assert_eq!(export["categorias"]["Suits"][0]["item"], "/Lotus/Suits/A");
    assert_eq!(export["categorias"]["Suits"][0]["quantidade"], 1);
    assert_eq!(export["cobertura"]["XPInfo"]["classificacao"], "contexto");
    assert_eq!(export["cobertura"]["FutureCategory"]["classificacao"], "a_classificar");
    assert!(export["categorias"]["LevelKeys"][0]["quantidade"].is_null());
    assert!(Snapshot::parse(&original[..original.len() - 1]).is_none());
}

#[test]
fn exports_the_warframe_of_the_active_loadout() {
    let mut document = fixture("000000010000000000000001", 5);
    let snapshot = Snapshot::parse(&serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(serde_json::to_value(snapshot.export("teste")).unwrap().get("warframe_atual").is_none());
    document["Suits"].as_array_mut().unwrap().push(json!({"ItemType": "/Lotus/Powersuits/Pagemaster/Pagemaster", "ItemId": {"$oid": "000000000000000000000002"}}));
    document["CurrentLoadOutIds"] = json!([{"$oid": "0000000000000000000000b2"}, {"$oid": "0000000000000000000000c1"}]);
    document["LoadOutPresets"] = json!({"NORMAL": [
        {"ItemId": {"$oid": "0000000000000000000000b1"}, "s": {"ItemId": {"$oid": "000000000000000000000001"}}},
        {"ItemId": {"$oid": "0000000000000000000000b2"}, "s": {"ItemId": {"$oid": "000000000000000000000002"}}}]});
    let snapshot = Snapshot::parse(&serde_json::to_vec(&document).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(snapshot.export("teste")).unwrap()["warframe_atual"], "/Lotus/Powersuits/Pagemaster/Pagemaster");
}

#[test]
fn compares_increases_and_decreases_only_for_verified_categories() {
    let before = Snapshot::parse(&serde_json::to_vec(&fixture("000000010000000000000001", 5)).unwrap()).unwrap();
    let mut modified = fixture("000000020000000000000001", 2);
    modified["MiscItems"].as_array_mut().unwrap().push(json!({"ItemType": "/Lotus/Items/Ferrite", "ItemCount": 4}));
    let after = Snapshot::parse(&serde_json::to_vec(&modified).unwrap()).unwrap();
    let result = serde_json::to_value(changes(&before.export("teste"), &after.export("teste")).unwrap()).unwrap();
    assert_eq!(result["itens"].as_array().unwrap().len(), 2);
    assert_eq!(result["itens"][0]["variacao"], 4);
    assert_eq!(result["itens"][1]["variacao"], -3);
}

#[test]
fn compares_legacy_and_grouped_formats_and_rejects_incomplete_coverage() {
    let folder = tempfile::tempdir().unwrap();
    let old = folder.path().join("legacy.json");
    let new = folder.path().join("snapshot.json");
    save(&old, &json!([
        {"categoria": "MiscItems", "item": "/Lotus/Items/A", "quantidade": 2},
        {"categoria": "MiscItems", "item": "Lotus/Items/A", "quantidade": 3}
    ]));
    let mut grouped = json!({
        "categorias": {"MiscItems": [{"item": "Lotus/Items/A", "quantidade": 5}]},
        "cobertura": {"MiscItems": {"registros_na_origem": 1, "classificacao": "inventario"}}
    });
    save(&new, &grouped);
    assert!(compare(&read_totals(&old).unwrap(), &read_totals(&new).unwrap()).differences.is_empty());
    grouped["cobertura"]["MiscItems"]["registros_na_origem"] = json!(2);
    save(&new, &grouped);
    assert!(read_totals(&new).is_err());
}

#[test]
fn exports_progress_foundry_times_and_riven_weapons() {
    let mut document = fixture("000000010000000000000001", 5);
    document["Affiliations"] = json!([{"Tag": "CetusSyndicate", "Standing": 1200, "Title": 2}]);
    document["DailyAffiliation"] = json!(21000);
    document["DailyAffiliationCetus"] = json!(400);
    document["SeasonChallengeHistory"] = json!([{"challenge": "/Lotus/Types/Challenges/Seasons/Daily/SeasonDailyBulletJump", "id": "001900180000000000000246"}]);
    document["PendingRecipes"] = json!([{"ItemType": "/Lotus/Types/Recipes/WarframeRecipes/RhinoHelmetBlueprint",
        "CompletionDate": {"$date": {"$numberLong": "1797000000000"}}, "ItemId": {"$oid": "000000000000000000000009"}}]);
    document["Upgrades"] = json!([{"ItemType": "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare", "ItemId": {"$oid": "00000000000000000000000a"},
        "UpgradeFingerprint": "{\"compat\":\"/Lotus/Weapons/Tenno/Rifle/Soma\",\"lvl\":8,\"rerolls\":3,\"buffs\":[]}"}]);
    let snapshot = Snapshot::parse(&serde_json::to_vec(&document).unwrap()).unwrap();
    let export = serde_json::to_value(snapshot.export("teste")).unwrap();
    assert_eq!(export["progresso"], json!({"maestria": 10, "sindicatos": [["CetusSyndicate", 1200, 2]],
        "reputacao_diaria": {"DailyAffiliation": 21000, "DailyAffiliationCetus": 400}, "nightwave_feitas": ["001900180000000000000246"]}));
    assert_eq!(export["categorias"]["PendingRecipes"][0]["atributos"]["Pronto"], 1797000000);
    assert_eq!(export["categorias"]["Upgrades"][0]["atributos"], json!({"Arma": "/Lotus/Weapons/Tenno/Rifle/Soma", "Rank": 8, "Rerolagens": 3}));
}
