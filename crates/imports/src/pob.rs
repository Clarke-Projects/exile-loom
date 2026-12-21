//! PoB 2 v0.26.0 reference import. Never infer stats or resolve arbitrary XML references.
use super::{ImportError, MAX_BYTES, Resolver, fail, resolved};
use base64::{
    Engine as _,
    engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD},
};
use flate2::{Decompress, FlushDecompress, Status};
use quick_xml::{
    Reader,
    events::{BytesStart, Event},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_POB_XML_BYTES: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 32;
const MAX_EVENTS: usize = 65_536;
const MAX_TEXT: usize = 128 * 1024;

#[derive(Clone, Debug)]
pub struct PobBuild {
    pub class: Option<String>,
    pub ascendancy: Option<String>,
    /// Explicit PoB planning level, not verified character state.
    pub level: Option<u16>,
    document: Value,
}
impl PobBuild {
    pub fn to_json(&self) -> Value {
        self.document.clone()
    }
}

#[derive(Default)]
struct Element {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .get(key)
            .map(String::as_str)
            .filter(|s| !s.is_empty() && *s != "nil")
    }
    fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |e| e.name == name)
    }
    fn one<'a>(&'a self, name: &'a str) -> Result<Option<&'a Element>, ImportError> {
        let mut i = self.named(name);
        let first = i.next();
        if i.next().is_some() {
            return Err(fail(name, "duplicate singleton section"));
        }
        Ok(first)
    }
}

fn xml_chars(s: &str) -> bool {
    s.chars().all(|c| matches!(c, '\t' | '\r' | '\n' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'))
}

fn inflate(code: &[u8]) -> Result<Vec<u8>, ImportError> {
    let compact: Vec<u8> = code
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    let compressed = if compact.contains(&b'=') {
        URL_SAFE.decode(&compact)
    } else {
        URL_SAFE_NO_PAD.decode(&compact)
    }
    .map_err(|_| {
        fail(
            "$",
            "expected a local PoB 2 XML document or URL-safe build code, not a link",
        )
    })?;
    let mut dec = Decompress::new(true);
    let mut out = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let input = dec.total_in() as usize;
        let output = dec.total_out() as usize;
        let status = dec
            .decompress(&compressed[input..], &mut chunk, FlushDecompress::None)
            .map_err(|_| fail("$", "invalid compressed PoB build code"))?;
        let produced = dec.total_out() as usize - output;
        if out.len() + produced > MAX_POB_XML_BYTES {
            return Err(fail("$", "inflated XML exceeds 4 MiB"));
        }
        out.extend_from_slice(&chunk[..produced]);
        if status == Status::StreamEnd {
            if dec.total_in() as usize != compressed.len() {
                return Err(fail("$", "trailing compressed data"));
            }
            return Ok(out);
        }
        if produced == 0 && dec.total_in() as usize == input {
            return Err(fail("$", "truncated compressed PoB build code"));
        }
    }
}

fn element(start: &BytesStart<'_>) -> Result<Element, ImportError> {
    let name = std::str::from_utf8(start.name().as_ref())
        .map_err(|_| fail("$", "invalid XML element name"))?
        .to_owned();
    if name.len() > 128 {
        return Err(fail("$", "XML element name too long"));
    }
    let mut attrs = BTreeMap::new();
    for a in start.attributes() {
        let a = a.map_err(|_| fail(&name, "malformed or duplicate XML attribute"))?;
        let key = std::str::from_utf8(a.key.as_ref())
            .map_err(|_| fail(&name, "invalid attribute name"))?;
        let value =
            std::str::from_utf8(&a.value).map_err(|_| fail(&name, "invalid attribute text"))?;
        if key.len() > 128 || attrs.len() >= 128 || value.len() > MAX_TEXT || value.contains('<') {
            return Err(fail(
                &name,
                "XML attribute exceeds limit or contains raw markup",
            ));
        }
        let decoded = quick_xml::escape::unescape(value)
            .map_err(|_| fail(&name, "illegal XML entity in attribute"))?;
        if !xml_chars(&decoded) {
            return Err(fail(&name, "invalid XML attribute character"));
        }
        attrs.insert(key.to_owned(), decoded.into_owned());
    }
    Ok(Element {
        name,
        attrs,
        ..Element::default()
    })
}

fn append_text(stack: &mut [Element], s: &str) -> Result<(), ImportError> {
    if !xml_chars(s) {
        return Err(fail("$", "invalid XML character"));
    }
    if let Some(e) = stack.last_mut() {
        if e.text.len() + s.len() > MAX_TEXT {
            return Err(fail(&e.name, "element text exceeds 128 KiB"));
        }
        e.text.push_str(s);
    } else if !s.trim().is_empty() {
        return Err(fail("$", "text outside XML root"));
    }
    Ok(())
}

fn append_element(
    stack: &mut [Element],
    root: &mut Option<Element>,
    e: Element,
) -> Result<(), ImportError> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(e);
    } else if root.is_none() {
        *root = Some(e);
    } else {
        return Err(fail("$", "multiple XML roots"));
    }
    Ok(())
}

fn parse_xml(xml: &[u8]) -> Result<Element, ImportError> {
    let xml = std::str::from_utf8(xml).map_err(|_| fail("$", "expected UTF-8 XML"))?;
    if !xml_chars(xml) {
        return Err(fail("$", "invalid XML character"));
    }
    let mut r = Reader::from_str(xml);
    r.config_mut().check_comments = true;
    let mut root = None;
    let mut stack = Vec::<Element>::new();
    for i in 0..MAX_EVENTS {
        let event = r.read_event().map_err(|_| {
            fail(
                "$",
                format!("malformed XML near byte {}", r.error_position()),
            )
        })?;
        match event {
            Event::Start(s) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(fail("$", "XML nesting exceeds 32 levels"));
                }
                stack.push(element(&s)?);
            }
            Event::Empty(s) => {
                if stack.len() >= MAX_DEPTH {
                    return Err(fail("$", "XML nesting exceeds 32 levels"));
                }
                append_element(&mut stack, &mut root, element(&s)?)?;
            }
            Event::End(e) => {
                let ended = stack
                    .pop()
                    .ok_or_else(|| fail("$", "unexpected close tag"))?;
                if ended.name.as_bytes() != e.name().as_ref() {
                    return Err(fail("$", "mismatched close tag"));
                }
                append_element(&mut stack, &mut root, ended)?;
            }
            Event::Text(s) => append_text(
                &mut stack,
                &s.decode().map_err(|_| fail("$", "invalid XML text"))?,
            )?,
            Event::CData(s) => append_text(
                &mut stack,
                &s.decode().map_err(|_| fail("$", "invalid XML CDATA"))?,
            )?,
            Event::GeneralRef(s) => {
                let name = s.decode().map_err(|_| fail("$", "invalid XML reference"))?;
                if name.len() > 16 || stack.is_empty() {
                    return Err(fail("$", "invalid or external XML entity"));
                }
                let wrapped = format!("&{name};");
                let decoded = quick_xml::escape::unescape(&wrapped)
                    .map_err(|_| fail("$", "custom XML entities are not allowed"))?;
                append_text(&mut stack, &decoded)?;
            }
            Event::Decl(d) if i == 0 => {
                if d.version().map_or(true, |v| v.as_ref() != b"1.0")
                    || d.encoding().is_some_and(|enc| {
                        enc.map_or(true, |enc| !enc.eq_ignore_ascii_case(b"UTF-8"))
                    })
                {
                    return Err(fail("$", "only XML 1.0 UTF-8 declarations are supported"));
                }
            }
            Event::Comment(_) => {}
            Event::Eof => {
                if !stack.is_empty() {
                    return Err(fail("$", "truncated XML"));
                }
                return root.ok_or_else(|| fail("$", "missing XML root"));
            }
            _ => {
                return Err(fail(
                    "$",
                    "XML DTDs, custom entities, and processing instructions are not allowed",
                ));
            }
        }
    }
    Err(fail("$", "XML event limit exceeded"))
}

fn number(el: &Element, key: &str, max: u32) -> Result<Option<u32>, ImportError> {
    el.attr(key)
        .map(|s| {
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(fail(&el.name, format!("invalid {key}")));
            }
            s.parse::<u32>()
                .ok()
                .filter(|v| *v <= max)
                .ok_or_else(|| fail(&el.name, format!("invalid {key}")))
        })
        .transpose()
}

fn node_ids(el: &Element) -> Result<Option<Vec<u32>>, ImportError> {
    let Some(s) = el.attrs.get("nodes") else {
        return Ok(None);
    };
    if s.trim().is_empty() {
        return Ok(Some(vec![]));
    }
    let mut nodes = Vec::new();
    for v in s.split(',') {
        if nodes.len() >= 4096 {
            return Err(fail(&el.name, "too many node IDs"));
        }
        let v = v.trim();
        if !v.bytes().all(|b| b.is_ascii_digit()) {
            return Err(fail(&el.name, "invalid node ID"));
        }
        nodes.push(v.parse().map_err(|_| fail(&el.name, "invalid node ID"))?);
    }
    Ok(Some(nodes))
}

fn slot(e: &Element) -> Result<Value, ImportError> {
    Ok(json!({
        "name": e.attr("name"), "item_id": number(e, "itemId", u32::MAX)?,
        "active": e.attr("active"), "note": e.attr("note"),
    }))
}

fn parse_items(e: &Element) -> Result<Value, ImportError> {
    let mut ids = BTreeSet::new();
    let mut items = Vec::new();
    for item in e.named("Item") {
        let id = number(item, "id", u32::MAX)?
            .filter(|id| *id != 0)
            .ok_or_else(|| fail("Items.Item", "missing valid PoB-local item ID"))?;
        if !ids.insert(id) {
            return Err(fail("Items.Item", "duplicate item ID"));
        }
        let ranges = item
            .named("ModRange")
            .map(|r| {
                Ok(json!({
                    "mod_index": number(r, "id", u32::MAX)?, "range": r.attr("range"),
                }))
            })
            .collect::<Result<Vec<_>, ImportError>>()?;
        let variants: BTreeMap<_, _> = [
            "variant",
            "variantAlt",
            "variantAlt2",
            "variantAlt3",
            "variantAlt4",
            "variantAlt5",
        ]
        .into_iter()
        .filter_map(|k| item.attr(k).map(|s| (k, s)))
        .collect();
        items.push(
            json!({"item_id":id, "note":item.text, "mod_ranges":ranges, "variants":variants}),
        );
    }
    let sets = e.named("ItemSet").map(|s| Ok(json!({
        "id":number(s,"id",u32::MAX)?, "title":s.attr("title"), "weapon_set":number(s,"weaponSet",3)?,
        "slots":s.named("Slot").map(slot).collect::<Result<Vec<_>,_>>()?,
        "rune_slots":s.named("RuneSlot").map(|r|json!({"slot_name":r.attr("slotName"),"rune_name":r.attr("runeName")})).collect::<Vec<_>>(),
    }))).collect::<Result<Vec<_>, ImportError>>()?;
    Ok(
        json!({"active_item_set":number(e,"activeItemSet",u32::MAX)?, "weapon_set":number(e,"weaponSet",3)?,
        "items":items, "item_sets":sets, "legacy_slots":e.named("Slot").map(slot).collect::<Result<Vec<_>,_>>()?}),
    )
}

fn gem(e: &Element, r: &impl Resolver, unresolved: &mut usize) -> Result<Value, ImportError> {
    // Socket order alone does not distinguish an active gem from a support or granted skill.
    let lookup = e.attr("gemId").or_else(|| e.attr("skillId"));
    let resolution = resolved(lookup.map_or_else(Vec::new, |id| {
        let mut all = r.gem_ids(id, false);
        all.extend(r.gem_ids(id, true));
        all
    }));
    *unresolved += usize::from(resolution.not_exact());
    Ok(
        json!({"gem_id":e.attr("gemId"),"skill_id":e.attr("skillId"),"variant_id":e.attr("variantId"),
        "catalog_id":resolution.exact_json(),"resolution":resolution.status(),"candidate_ids":resolution.candidates_json(),
        "name":e.attr("nameSpec"),"level":number(e,"level",u16::MAX as u32)?,"quality":e.attr("quality"),
        "enabled":e.attr("enabled"),"corrupted":e.attr("corrupted"),"corruption_level":e.attr("corruptLevel"),
        "count":number(e,"count",u16::MAX as u32)?,"note":e.attr("note")}),
    )
}

fn skill(e: &Element, r: &impl Resolver, unresolved: &mut usize) -> Result<Value, ImportError> {
    Ok(
        json!({"label":e.attr("label"),"slot":e.attr("slot"),"source":e.attr("source"),
        "enabled":e.attr("enabled"),"removed":e.attr("removed"),"weapon_sets":[e.attr("set1"),e.attr("set2"),e.attr("set3")],
        "gems":e.named("Gem").map(|g|gem(g,r,unresolved)).collect::<Result<Vec<_>,_>>()?}),
    )
}

fn parse_skills(
    e: &Element,
    r: &impl Resolver,
    unresolved: &mut usize,
) -> Result<Value, ImportError> {
    let sets=e.named("SkillSet").map(|s|Ok(json!({
        "id":number(s,"id",u32::MAX)?,"title":s.attr("title"),
        "skill_groups":s.named("Skill").map(|g|skill(g,r,unresolved)).collect::<Result<Vec<_>,_>>()?,
    }))).collect::<Result<Vec<_>,ImportError>>()?;
    Ok(
        json!({"active_skill_set":number(e,"activeSkillSet",u32::MAX)?,"skill_sets":sets,
        "legacy_skill_groups":e.named("Skill").map(|g|skill(g,r,unresolved)).collect::<Result<Vec<_>,_>>()?}),
    )
}

// These are source-local PoB choice IDs, not trusted calculator effects.
fn variant_overrides(e: &Element) -> Result<Vec<Value>, ImportError> {
    let Some(overrides) = e.one("Overrides")? else {
        return Ok(Vec::new());
    };
    let mut seen = BTreeSet::new();
    overrides
        .named("VariantOverride")
        .map(|choice| {
            let id = |key| {
                number(choice, key, u32::MAX)?
                    .filter(|id| *id != 0)
                    .ok_or_else(|| {
                        fail(
                            "Spec.Overrides.VariantOverride",
                            format!("missing valid {key}"),
                        )
                    })
            };
            let node = id("nodeId")?;
            let effect = id("effectId")?;
            if !seen.insert(node) {
                return Err(fail(
                    "Spec.Overrides.VariantOverride",
                    "duplicate node choice",
                ));
            }
            Ok(json!({"node_id":node,"effect_id":effect}))
        })
        .collect()
}

fn spec(e: &Element, r: &impl Resolver, unresolved: &mut usize) -> Result<Value, ImportError> {
    let nodes = node_ids(e)?.map(|ids| {
        ids.into_iter()
            .map(|id| {
                let exact = resolved(
                    r.passive_ids(&id.to_string())
                        .into_iter()
                        .filter(|x| *x == id)
                        .collect(),
                );
                *unresolved += usize::from(exact.not_exact());
                json!({"source_id":id,"node_id":exact.exact_json(),"resolution":exact.status()})
            })
            .collect::<Vec<_>>()
    });
    let mut weapon_sets = Vec::new();
    for (i, key) in ["WeaponSet1", "WeaponSet2", "WeaponSet3"]
        .into_iter()
        .enumerate()
    {
        if let Some(w) = e.one(key)? {
            weapon_sets.push(json!({"set":i+1,"nodes":node_ids(w)?}));
        }
    }
    let mut sockets = Vec::new();
    if let Some(s) = e.one("Sockets")? {
        for s in s.named("Socket") {
            sockets.push(json!({"node_id":number(s,"nodeId",u32::MAX)?,"item_id":number(s,"itemId",u32::MAX)?}));
        }
    }
    let notes = e
        .one("Notes")?
        .map(|n| {
            n.named("Note")
                .map(|n| {
                    Ok(json!({"node_id":number(n,"nodeId",u32::MAX)?,
        "note":if n.text.is_empty(){n.attr("text")}else{Some(n.text.as_str())}}))
                })
                .collect::<Result<Vec<_>, ImportError>>()
        })
        .transpose()?;
    Ok(
        json!({"title":e.attr("title"),"tree_version":e.attr("treeVersion"),"class_internal_id":e.attr("classInternalId"),
        "ascendancy_internal_id":e.attrs.get("ascendancyInternalId"),"legacy_class_id":e.attr("classId"),
        "legacy_ascendancy_id":e.attr("ascendClassId"),"mastery_effects":e.attr("masteryEffects"),
        "nodes":nodes,"has_legacy_url":e.one("URL")?.is_some(),"weapon_sets":weapon_sets,"sockets":sockets,"notes":notes,
        "variant_overrides":variant_overrides(e)?}),
    )
}

/// Parse a local UTF-8 PoB 2 XML document or URL-safe zlib build code.
pub fn parse_pob(bytes: &[u8], r: &impl Resolver) -> Result<PobBuild, ImportError> {
    if bytes.len() > MAX_POB_XML_BYTES {
        return Err(fail("$", "input exceeds 4 MiB"));
    }
    let bytes = bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF])
        .unwrap_or(bytes)
        .trim_ascii();
    let xml = if bytes.starts_with(b"<") {
        std::borrow::Cow::Borrowed(bytes)
    } else {
        if bytes.len() > MAX_BYTES {
            return Err(fail("$", "encoded build code exceeds 2 MiB"));
        }
        std::borrow::Cow::Owned(inflate(bytes)?)
    };
    let root = parse_xml(&xml)?;
    if root.name != "PathOfBuilding2" {
        return Err(fail("$", "expected the PathOfBuilding2 root (PoE 2 only)"));
    }
    let build = root
        .one("Build")?
        .ok_or_else(|| fail("$", "missing Build section"))?;
    let class = build.attr("className").map(str::to_owned);
    let ascendancy = build.attr("ascendClassName").map(str::to_owned);
    let level = number(build, "level", 100)?.map(|n| n as u16);
    if level == Some(0) {
        return Err(fail("Build.level", "expected level 1–100"));
    }
    let mut gems_unresolved = 0;
    let mut nodes_unresolved = 0;
    let equipment = root.one("Items")?.map(parse_items).transpose()?;
    let skills = root
        .one("Skills")?
        .map(|e| parse_skills(e, r, &mut gems_unresolved))
        .transpose()?;
    let mut trees = Vec::new();
    let tree = root.one("Tree")?;
    if let Some(t) = tree {
        for s in t.named("Spec") {
            trees.push(spec(s, r, &mut nodes_unresolved)?);
        }
    }
    if let Some(s) = root.one("Spec")? {
        trees.push(spec(s, r, &mut nodes_unresolved)?);
    }
    let active_spec = tree
        .map(|t| number(t, "activeSpec", u32::MAX))
        .transpose()?
        .flatten();
    let mut warnings = vec![
        "PoB reference only. Item text and modifier range selectors are not native calculator rolls.",
    ];
    if class.is_none() {
        warnings.push("Character class was not declared in Build.");
    }
    if level.is_none() {
        warnings.push("Character level was not declared in Build.");
    }
    if nodes_unresolved > 0 {
        warnings.push("Some passive IDs were not verified in the resolver catalog.");
    }
    if gems_unresolved > 0 {
        warnings.push("Some gem IDs were not verified uniquely in the resolver catalog.");
    }
    if trees
        .iter()
        .any(|t| t["has_legacy_url"] == true && t["nodes"].is_null())
    {
        warnings.push("Some trees have a legacy URL and no explicit node IDs; the URL was not decoded or opened.");
    }
    let title = build.attr("title").or_else(|| build.attr("name"));
    let document = json!({"schema":1,"format":"pob2","title":title,"class":class,"ascendancy":ascendancy,"level":level,
        "target_version":build.attr("targetVersion"),"notes":root.one("Notes")?.map(|n|n.text.as_str()),
        "equipment":equipment,"skills":skills,"passives":{"active_spec":active_spec,"specs":trees},
        "unresolved_gems":gems_unresolved,"unresolved_nodes":nodes_unresolved,"warnings":warnings});
    Ok(PobBuild {
        class,
        ascendancy,
        level,
        document,
    })
}
