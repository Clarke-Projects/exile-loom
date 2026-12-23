//! Exact socketed jewel edits for the native scoped-route jewel engine. Radius
//! previews that are not native-equippable do not become writable MCP records.
use crate::{Result, drafts::Workspace};
use passives::jewels::{Jewel, JewelContext};
use serde_json::Value;
use std::path::Path;

pub const OPS: &[&str] = &["equip_jewel", "remove_jewel"];
pub fn is_operation(op: &Value) -> bool {
    op["op"].as_str().is_some_and(|name| OPS.contains(&name))
}

fn decode(op: &Value) -> Result<(&str, Option<Jewel>)> {
    let fields = op.as_object().ok_or("Expected a jewel operation object.")?;
    let node = op["node_id"]
        .as_str()
        .filter(|s| s.parse::<u32>().is_ok_and(|n| n.to_string() == *s))
        .ok_or("Expected exact jewel socket passive ID.")?;
    match op["op"].as_str() {
        Some("remove_jewel") if fields.len() == 2 => Ok((node, None)),
        Some("equip_jewel") if fields.len() == 3 && fields.contains_key("jewel") => {
            Ok((node, Some(Jewel::from_json(&op["jewel"])?)))
        }
        _ => Err("Unknown jewel operation or fields.".into()),
    }
}
pub fn parse(op: &Value) -> Result<Value> {
    decode(op)?;
    Ok(op.clone())
}
pub fn replay(op: &Value, workspace: &mut Workspace, release: &Path, class: &str) -> Result<()> {
    let (node, jewel) = decode(op)?;
    let ctx = JewelContext::open(release, class)?;
    let (routes, set) = ctx.checked_state(
        workspace
            .weapon_scope
            .as_ref()
            .ok_or("Enable scoped passive routes and allocate a shared jewel socket first.")?,
        workspace.jewels.as_ref(),
    )?;
    if !ctx.is_ordinary_socket(node)
        || !routes
            .allocated(passives::weapon_sets::Scope::Shared)
            .contains(node)
    {
        return Err("The jewel socket must be allocated in the shared route.".into());
    }
    workspace.jewels = Some(set.equip(node, jewel, &ctx, &routes)?.to_json());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_jewel_requires_a_shared_allocated_socket_and_verified_rolls() {
        let release = catalog::default_release();
        let mut ws = Workspace::default();
        let op = json!({"op":"equip_jewel","node_id":"28544","jewel":{
            "id":passives::jewels::SAPPHIRE_ID,"rarity":"Rare","mods":[{"id":"JewelEnergyShield","roll":18}]}});
        assert!(replay(&op, &mut ws, &release, "Witch").is_err());
        ws.weapon_scope = Some(
            json!({"schema":1,"class":"Witch","sharedPool":15,"perSetCap":1,
            "shared":["44871","56216","9485","60685","1826","39037","57710","40783","15358","10320","14548","3443","55180","28544"],
            "set1":["53975"],"set2":["30346"]}),
        );
        replay(&op, &mut ws, &release, "Witch").unwrap();
        let prior = ws.clone();
        let mut bad = op.clone();
        bad["jewel"]["mods"][0]["roll"] = json!(999);
        assert!(replay(&bad, &mut ws, &release, "Witch").is_err());
        assert_eq!(ws, prior);
        bad = op.clone();
        bad["node_id"] = json!("53975");
        assert!(replay(&bad, &mut ws, &release, "Witch").is_err());
        assert_eq!(ws, prior);
        for _ in 0..2 {
            replay(
                &json!({"op":"remove_jewel","node_id":"28544"}),
                &mut ws,
                &release,
                "Witch",
            )
            .unwrap();
        }
        assert!(
            ws.jewels.unwrap()["socketed"]
                .as_object()
                .unwrap()
                .is_empty()
        );
    }
}
