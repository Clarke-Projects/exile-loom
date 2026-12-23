//! Shared decoder for untrusted native backups and MCP requests. Reject
//! duplicate object keys at every depth rather than silently accepting
//! whichever conflicting value happens to be last. Callers apply their
//! own byte limits and domain schema after this syntax/identity check.
use serde_core::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::fmt;

struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct JsonVisitor;
        impl<'de> Visitor<'de> for JsonVisitor {
            type Value = Unique;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON without duplicate object keys")
            }
            fn visit_bool<E: Error>(self, v: bool) -> Result<Unique, E> {
                Ok(Unique(Value::Bool(v)))
            }
            fn visit_i64<E: Error>(self, v: i64) -> Result<Unique, E> {
                Ok(Unique(Value::from(v)))
            }
            fn visit_u64<E: Error>(self, v: u64) -> Result<Unique, E> {
                Ok(Unique(Value::from(v)))
            }
            fn visit_f64<E: Error>(self, v: f64) -> Result<Unique, E> {
                let v = serde_json::Number::from_f64(v)
                    .ok_or_else(|| E::custom("Non-finite number"))?;
                Ok(Unique(Value::Number(v)))
            }
            fn visit_str<E: Error>(self, v: &str) -> Result<Unique, E> {
                Ok(Unique(Value::String(v.to_owned())))
            }
            fn visit_string<E: Error>(self, v: String) -> Result<Unique, E> {
                Ok(Unique(Value::String(v)))
            }
            fn visit_unit<E: Error>(self) -> Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
                let mut out = vec![];
                while let Some(Unique(v)) = a.next_element()? {
                    out.push(v);
                }
                Ok(Unique(Value::Array(out)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Unique, A::Error> {
                let mut out = Map::new();
                while let Some(key) = a.next_key::<String>()? {
                    if out.contains_key(&key) {
                        return Err(A::Error::custom("Duplicate JSON object key"));
                    }
                    let Unique(v) = a.next_value()?;
                    out.insert(key, v);
                }
                Ok(Unique(Value::Object(out)))
            }
        }
        d.deserialize_any(JsonVisitor)
    }
}

pub fn parse(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice::<Unique>(bytes).map(|v| v.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_json_values_preserved_and_nested_or_escaped_duplicates_refused() {
        let v = br#"{"x":[1,-2,3.5,true,null,{"a":"text"}],"y":{}}"#;
        assert_eq!(
            parse(v).unwrap(),
            serde_json::from_slice::<Value>(v).unwrap()
        );
        for v in [
            br#"{"x":1,"x":2}"#.as_slice(),
            br#"{"x":[{"a":1,"\u0061":2}]}"#.as_slice(),
            br#"{"x":1}{"x":2}"#.as_slice(),
        ] {
            assert!(parse(v).is_err());
        }
        assert!(parse(br#"{"x":{"a":1},"y":{"a":2}}"#).is_ok());
    }
}
