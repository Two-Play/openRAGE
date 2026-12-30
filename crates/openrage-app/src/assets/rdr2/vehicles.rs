//! Vehicles of Red Dead Redemption 2: `vehicles.meta` and `handling.meta` as in GTA V, the models from
//! `vehicles.rpf`. The colours and liveries come with the model.

use std::path::Path;

use super::super::Asset;
use super::super::vehicles::{self, Found, parse_handling_meta, parse_vehicles_meta};
use super::{File, LANGUAGE, TEXTS, add_texts, files};

const DEFINITIONS: &str = "/data/levels/rdr3/vehicles.meta";
const HANDLING: &str = "/data/handling.meta";
const MODELS: &str = "/levels/rdr3/vehicles.rpf";

pub(super) fn catalogue(game_dir: &Path) -> Vec<Asset> {
    let inside = |path: &str| path.ends_with(MODELS) || path.ends_with(LANGUAGE);
    let is_meta = |path: &str| path.ends_with(DEFINITIONS) || path.ends_with(HANDLING);
    let wanted = |path: &str| is_meta(path) || path.ends_with(TEXTS) || is_model(path);
    let mut found = Found::default();
    for file in files::find(game_dir, &inside, &wanted) {
        add(&file, &mut found);
    }
    found.vehicles().into_iter().map(vehicles::asset).filter(|v| !is_stand_in(&v.name)).map(finish).collect()
}

/// The box that stands in for a locomotive.
fn is_stand_in(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with("dummy")
}

fn add(file: &File, found: &mut Found) {
    let lower = file.path.to_ascii_lowercase();
    if is_model(&lower) {
        if let Some(name) = vehicles::model_name(&lower) {
            found.models.entry(name).or_default().push(file.path.clone());
        }
    } else if lower.ends_with(TEXTS) {
        add_texts(file, &mut found.texts);
    } else if let Some(xml) = file.xml() {
        match lower.ends_with(HANDLING) {
            true => found.handling.extend(parse_handling_meta(&xml)),
            false => found.metas.push((file.path.clone(), parse_vehicles_meta(&xml))),
        }
    }
}

fn is_model(path: &str) -> bool {
    path.contains(&format!("{MODELS}/")) && vehicles::model_name(path).is_some()
}

/// Boats and trains have a type, but no class. What pulls a cart has neither gears nor a top speed: the file has
/// the numbers all the same.
fn finish(mut asset: Asset) -> Asset {
    if asset.class.is_empty() {
        asset.class = std::mem::take(&mut asset.info);
    }
    asset.stats.retain(|(key, _, _)| *key == "mass");
    asset
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<CVehicleModelInfo__InitDataList><InitDatas>
        <Item><modelName>zzcart</modelName><handlingId>zz</handlingId><vehicleClass>VC_CART</vehicleClass>
         <type>VEHICLE_TYPE_DRAFT</type></Item>
        <Item><modelName>ZzFerry</modelName><handlingId>zz</handlingId><vehicleClass />
         <type>VEHICLE_TYPE_BOAT</type></Item></InitDatas></CVehicleModelInfo__InitDataList>"#;
    const NUMBERS: &str = r#"<CHandlingDataMgr><HandlingData><Item type="CHandlingData"><HandlingName>ZZ</HandlingName>
        <fMass value="250.000000" /><nInitialDriveGears value="5" /></Item></HandlingData></CHandlingDataMgr>"#;

    #[test]
    fn a_boat_has_its_type_as_class_and_handling_is_found_as_the_game_spells_it() {
        let mut found = Found::default();
        found.metas.push(("a/vehicles.meta".to_owned(), parse_vehicles_meta(XML)));
        found.handling.extend(parse_handling_meta(NUMBERS));
        found.models.insert("zzferry".to_owned(), vec!["old/zzferry.yft".to_owned(), "new/zzferry.yft".to_owned()]);
        let list: Vec<Asset> = found.vehicles().into_iter().map(vehicles::asset).map(finish).collect();
        let [cart, ferry] = list.as_slice() else { panic!("{list:?}") };
        assert_eq!((cart.class.as_str(), cart.info.as_str()), ("cart", "draft"));
        assert_eq!((ferry.class.as_str(), ferry.info.as_str()), ("boat", ""));
        assert_eq!(ferry.model_path.as_deref(), Some("new/zzferry.yft"));
        assert_eq!(ferry.stats, [("mass", "250".to_owned(), "kg")]);
        assert_eq!(cart.model_path, None);
    }

    #[test]
    fn wheels_and_finer_models_are_no_vehicles() {
        assert!(is_stand_in("zzTrainDummy") && !is_stand_in("zzcart"));
        assert!(is_model("packs_0.rpf/packs/base/levels/rdr3/vehicles.rpf/zzcart.yft"));
        assert!(!is_model("packs_0.rpf/packs/base/levels/rdr3/vehicles.rpf/zzcart_hi.yft"));
        assert!(!is_model("levels_3.rpf/levels/rdr3/props/zz.rpf/zzcart.yft"));
    }
}
