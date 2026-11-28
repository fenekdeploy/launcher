//! What each part of an advancement with many is: the biome of
//! «Adventuring Time», the dish of Farmer's Delight's «Master Chef». The game
//! shows only a count; the launcher names the parts left from the criteria's
//! conditions, in the words of the game's and the mods' language files.

use serde_json::Value;

use super::sources::resource_id;

/// Parts named for one advancement, at most.
pub const MAX_PARTS: usize = 200;

/// What a criterion is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Item,
    Block,
    Biome,
    Structure,
    Entity,
    Effect,
}

/// The thing a criterion names, and the language keys its name may have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    pub id: String,
    pub kind: Kind,
    pub keys: Vec<String>,
}

impl Subject {
    fn new(id: &str, kind: Kind) -> Option<Self> {
        // A tag (`#minecraft:logs`) names no one thing.
        if id.starts_with('#') {
            return None;
        }
        let id = resource_id(id)?;
        let (namespace, path) = id.split_once(':')?;
        let key = |prefix: &str| format!("{prefix}.{namespace}.{}", path.replace('/', "."));
        let keys = match kind {
            Kind::Item => vec![key("item"), key("block")],
            Kind::Block => vec![key("block")],
            Kind::Biome => vec![key("biome")],
            Kind::Structure => Vec::new(),
            Kind::Entity => vec![key("entity")],
            Kind::Effect => vec![key("effect")],
        };
        Some(Self { id, kind, keys })
    }

    /// An item the part's icon is drawn from.
    pub fn item(&self) -> Option<&str> {
        matches!(self.kind, Kind::Item | Kind::Block).then_some(self.id.as_str())
    }
}

/// The first id of a string or a list of them.
fn first(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => Some(s),
        Value::Array(list) => list.first()?.as_str(),
        _ => None,
    }
}

/// An item predicate's item: `items` since 1.20.5, `item` before.
fn item_of(predicate: &Value) -> Option<&str> {
    predicate
        .get("items")
        .and_then(first)
        .or_else(|| predicate.get("item").and_then(Value::as_str))
}

/// A field of a predicate: plain before 26.1, with `minecraft:` since.
fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    value
        .get(name)
        .or_else(|| value.get(format!("minecraft:{name}")))
}

/// An entity predicate: in a list of conditions since 1.16, in one condition
/// since 26.1, the predicate itself before.
fn entity_predicate(value: &Value) -> Option<&Value> {
    match value {
        Value::Array(list) => list.iter().find_map(|c| c.get("predicate")),
        Value::Object(_) => value.get("predicate").or(Some(value)),
        _ => None,
    }
}

/// An entity predicate's entity type.
fn entity_type(predicate: &Value) -> Option<&str> {
    predicate
        .get("minecraft:entity_type")
        .or_else(|| predicate.get("entity_type"))
        .or_else(|| predicate.get("type"))
        .and_then(first)
}

/// What one criterion of an advancement file is about, when the game's
/// usual triggers tell.
pub fn subject(criterion: &Value) -> Option<Subject> {
    let trigger = criterion.get("trigger")?.as_str()?;
    let trigger = trigger.strip_prefix("minecraft:").unwrap_or(trigger);
    let c = criterion.get("conditions")?;
    match trigger {
        "inventory_changed" => {
            let items = c.get("items")?.as_array()?;
            // One item each: a criterion of several is not one thing.
            let [one] = items.as_slice() else {
                return None;
            };
            Subject::new(item_of(one)?, Kind::Item)
        }
        "consume_item" | "filled_bucket" | "enchanted_item" | "item_durability_changed" => {
            Subject::new(item_of(c.get("item")?)?, Kind::Item)
        }
        "placed_block" => {
            let block = c.get("block").and_then(Value::as_str).or_else(|| {
                c.get("location")?
                    .as_array()?
                    .iter()
                    .find_map(|l| l.get("block").and_then(Value::as_str))
            })?;
            Subject::new(block, Kind::Block)
        }
        "location" | "slept_in_bed" | "hero_of_the_village" => {
            let place = c
                .get("player")
                .and_then(entity_predicate)
                .and_then(|p| field(p, "location"))
                .or_else(|| c.get("location"))?;
            if let Some(biome) = place
                .get("biomes")
                .and_then(first)
                .or_else(|| place.get("biome").and_then(Value::as_str))
            {
                return Subject::new(biome, Kind::Biome);
            }
            let structure = place
                .get("structures")
                .and_then(first)
                .or_else(|| place.get("structure").and_then(Value::as_str))
                .or_else(|| place.get("feature").and_then(Value::as_str))?;
            Subject::new(structure, Kind::Structure)
        }
        "player_killed_entity" | "summoned_entity" | "tame_animal" => {
            let kind = entity_type(entity_predicate(c.get("entity")?)?)?;
            Subject::new(kind, Kind::Entity)
        }
        "bred_animals" => {
            let kind = entity_type(entity_predicate(c.get("child")?)?)?;
            Subject::new(kind, Kind::Entity)
        }
        "effects_changed" => {
            let effects = c.get("effects")?.as_object()?;
            let [(effect, _)] = effects.iter().collect::<Vec<_>>()[..] else {
                return None;
            };
            Subject::new(effect, Kind::Effect)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(value: Value) -> Option<(String, Kind)> {
        subject(&value).map(|s| (s.id, s.kind))
    }

    #[test]
    fn criteria_name_what_they_are_about() {
        let item = |id: &str| Some((id.to_owned(), Kind::Item));
        assert_eq!(
            of(json!({"trigger": "minecraft:inventory_changed",
                "conditions": {"items": [{"items": "aether:gravitite_boots"}]}})),
            item("aether:gravitite_boots")
        );
        assert_eq!(
            of(json!({"trigger": "minecraft:inventory_changed",
                "conditions": {"items": [{"items": ["the_bumblezone:super_candle"]}]}})),
            item("the_bumblezone:super_candle")
        );
        assert_eq!(
            of(json!({"trigger": "minecraft:consume_item",
                "conditions": {"item": {"items": "farmersdelight:beef_stew"}}})),
            item("farmersdelight:beef_stew")
        );
        // 1.12 spelling.
        assert_eq!(
            of(json!({"trigger": "minecraft:consume_item",
                "conditions": {"item": {"item": "minecraft:apple"}}})),
            item("minecraft:apple")
        );
        assert_eq!(
            of(
                json!({"trigger": "minecraft:placed_block", "conditions": {"location": [
                {"condition": "minecraft:block_state_property", "block": "minecraft:beetroots"}]}})
            ),
            Some(("minecraft:beetroots".into(), Kind::Block))
        );
        assert_eq!(
            of(
                json!({"trigger": "minecraft:location", "conditions": {"player": [
                {"condition": "minecraft:entity_properties", "entity": "this",
                 "predicate": {"location": {"biomes": "minecraft:plains"}}}]}})
            ),
            Some(("minecraft:plains".into(), Kind::Biome))
        );
        assert_eq!(
            of(
                json!({"trigger": "minecraft:location", "conditions": {"player": [
                {"predicate": {"location": {"structures": "the_bumblezone:bee_house"}}}]}})
            ),
            Some(("the_bumblezone:bee_house".into(), Kind::Structure))
        );
        assert_eq!(
            of(
                json!({"trigger": "minecraft:player_killed_entity", "conditions": {"entity": [
                {"predicate": {"type": "minecraft:zombie"}}]}})
            ),
            Some(("minecraft:zombie".into(), Kind::Entity))
        );
        // 26.1: one condition, fields with `minecraft:`.
        assert_eq!(
            of(
                json!({"trigger": "minecraft:player_killed_entity", "conditions": {"entity": {
                "type": "minecraft:entity_properties", "entity": "this",
                "predicate": {"minecraft:entity_type": "minecraft:blaze"}}}})
            ),
            Some(("minecraft:blaze".into(), Kind::Entity))
        );
        assert_eq!(
            of(
                json!({"trigger": "minecraft:location", "conditions": {"player": {
                "type": "minecraft:entity_properties", "entity": "this",
                "predicate": {"minecraft:location": {"biomes": "minecraft:basalt_deltas"}}}}})
            ),
            Some(("minecraft:basalt_deltas".into(), Kind::Biome))
        );
        assert_eq!(
            of(
                json!({"trigger": "minecraft:bred_animals", "conditions": {"child": [
                {"predicate": {"type": "minecraft:cow"}}]}})
            ),
            Some(("minecraft:cow".into(), Kind::Entity))
        );
        assert_eq!(
            of(json!({"trigger": "minecraft:effects_changed",
                "conditions": {"effects": {"minecraft:speed": {}}}})),
            Some(("minecraft:speed".into(), Kind::Effect))
        );
    }

    #[test]
    fn what_names_no_one_thing_gives_nothing() {
        assert_eq!(
            of(json!({"trigger": "minecraft:inventory_changed",
                "conditions": {"items": [{"items": "#minecraft:logs"}]}})),
            None
        );
        assert_eq!(
            of(json!({"trigger": "minecraft:inventory_changed",
                "conditions": {"items": [{"items": "a:x"}, {"items": "a:y"}]}})),
            None
        );
        assert_eq!(
            of(json!({"trigger": "mekanism:teleport", "conditions": {}})),
            None
        );
        assert_eq!(
            of(json!({"trigger": "minecraft:inventory_changed",
                "conditions": {"items": [{"items": "../../etc"}]}})),
            None
        );
        assert_eq!(of(json!("junk")), None);
        assert_eq!(of(json!({"trigger": 7})), None);
        let s = subject(
            &json!({"trigger": "minecraft:location", "conditions": {"player": [
            {"predicate": {"location": {"biomes": "mod:deep/caves"}}}]}}),
        )
        .unwrap();
        assert_eq!(s.keys, ["biome.mod.deep.caves"]);
        assert_eq!(s.item(), None);
    }
}
