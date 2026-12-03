//! Serde readers for the bridge's JSON, as forgiving as [`JsonExt`]: the models derive `Deserialize` with
//! `#[serde(default)]` (a field left out takes its default) and name one of these with `deserialize_with` on each
//! field, so that a field of another type than expected (a number sent as a float or a string, a flag as 0 or 1, a
//! list as null, an object as nothing at all) reads as its default instead of failing the whole answer. One odd field
//! never blanks the farmer's view of the world.
//!
//! Scalars are read through `JsonExt` (`int`, `float`, `flag`, `text` ...); nested models through [`nested`] and
//! [`opt`], which read an object as the model and anything else as nothing; lists of models through [`list`] and
//! [`slots`], which keep each item that is an object.

use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::JsonExt;

/// A model read from a part of an answer: its default when that part is not an object at all.
pub fn model<T: DeserializeOwned + Default>(v: &Value) -> T {
    T::deserialize(v).unwrap_or_default()
}

/// The field as it came, whatever its type.
fn any<'de, D: Deserializer<'de>>(d: D) -> Result<Value, D::Error> {
    Value::deserialize(d)
}

/// A whole number, as [`JsonExt::int`] reads one (a float towards zero, a bool, a string of digits; 0 otherwise).
pub fn int<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(any(d)?.int())
}

/// A whole number when it is one; `None` for null and anything else.
pub fn int_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(any(d)?.as_i64())
}

/// A number as a float (0.0 for anything that is not a number).
pub fn float<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(any(d)?.float())
}

/// True only for `true` and numbers other than 0.
pub fn flag<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(any(d)?.flag())
}

/// A bool when it is one; `None` for null and anything else.
pub fn flag_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(any(d)?.as_bool())
}

/// A string as it is, a number or a bool as its text, "" for null.
pub fn text<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(any(d)?.text())
}

/// A string; "" for anything that is not one.
pub fn string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(any(d)?.s().to_string())
}

/// A string when it is one; `None` for null and anything else.
pub fn string_opt<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(any(d)?.as_str().map(str::to_string))
}

/// A string that is there and not empty; `None` for "", null and anything else.
pub fn nonempty<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(any(d)?.as_str().filter(|s| !s.is_empty()).map(str::to_string))
}

/// The strings of a list (other items skipped; none for anything that is not a list).
pub fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(any(d)?.strings())
}

/// The items of a list, each read as [`flag`] reads one.
pub fn flags<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<bool>, D::Error> {
    Ok(any(d)?.list().iter().map(JsonExt::flag).collect())
}

/// Tiles sent as `[[x, y], ...]` (items that are not a pair of numbers skipped).
pub fn tiles<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(i64, i64)>, D::Error> {
    Ok(tiles_of(&any(d)?))
}

/// The tiles of a list `[[x, y], ...]`, as [`tiles`] reads them.
pub fn tiles_of(v: &Value) -> Vec<(i64, i64)> {
    v.list().iter().filter_map(tile_of).collect()
}

/// A tile sent as `[x, y]`; `None` for anything else.
pub fn tile<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(i64, i64)>, D::Error> {
    Ok(tile_of(&any(d)?))
}

/// A tile `[x, y]` (more items after the two are ignored); `None` for anything else.
fn tile_of(v: &Value) -> Option<(i64, i64)> {
    match v.list() {
        [x, y, ..] => Some((x.int(), y.int())),
        _ => None,
    }
}

/// An object of numbers by name (`{"Pierre": 50}`), each read as [`int`] reads one.
pub fn ints<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, i64>, D::Error> {
    Ok(any(d)?.entries().map(|(k, n)| (k.clone(), n.int())).collect())
}

/// An object of flags by name, each read as [`flag`] reads one.
pub fn flag_map<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, bool>, D::Error> {
    Ok(any(d)?.entries().map(|(k, b)| (k.clone(), b.flag())).collect())
}

/// An object of strings by name, in the order sent, each read as [`string`] reads one.
pub fn string_entries<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, String)>, D::Error> {
    Ok(any(d)?.entries().map(|(k, s)| (k.clone(), s.s().to_string())).collect())
}

/// A nested model: an object read as `T`, anything else (null too) as `T`'s default.
pub fn nested<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Obj::<T>::deserialize(d)?.0.unwrap_or_default())
}

/// A model that may be missing: an object read as `T`, anything else (null too) as `None`.
pub fn opt<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Obj::<T>::deserialize(d)?.0)
}

/// A list of models: each item that is an object, read as `T` (the rest skipped; none for anything not a list).
pub fn list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(slots::<D, T>(d)?.into_iter().flatten().collect())
}

/// A list of places that each may hold a model (an inventory's slots): an object read as `T`, anything else as an
/// empty place.
pub fn slots<'de, D, T>(d: D) -> Result<Vec<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(d.deserialize_any(ListVisitor::<Obj<T>>(PhantomData))?.unwrap_or_default().into_iter().map(|o| o.0).collect())
}

/// A list that may be left out: `None` for null, else its items that are objects, read as `T` (none for anything
/// that is not a list).
pub fn sent<'de, D, T>(d: D) -> Result<Option<Vec<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(d.deserialize_any(ListVisitor::<Obj<T>>(PhantomData))?.map(|items| items.into_iter().filter_map(|o| o.0).collect()))
}

/// An object of models by name, in the order sent: each entry whose value is an object, read as `T`.
pub fn entries<'de, D, T>(d: D) -> Result<Vec<(String, T)>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    d.deserialize_any(EntriesVisitor::<T>(PhantomData))
}

/// A table of the game's data by id (an object of objects, `{"24": {...}, ...}`), in the order sent: each entry whose
/// value is an object, read as `T`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table<T>(pub Vec<(String, T)>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Table<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        entries(d).map(Table)
    }
}

/// What comes in place of a nested model: `Some` for an object read as `T`, `None` for null and anything else.
pub struct Obj<T>(pub Option<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Obj<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ObjVisitor::<T>(PhantomData)).map(Obj)
    }
}

/// The scalars that stand in for a model, a list or an object of models: each reads as `$empty` (whatever the visitor
/// gives for "nothing"), null as `$null`.
macro_rules! nothing_for_scalars {
    ($empty:expr) => {
        nothing_for_scalars!($empty, $empty);
    };
    ($empty:expr, $null:expr) => {
        fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok($empty)
        }
        fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
            Ok($empty)
        }
        fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
            Ok($empty)
        }
        fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
            Ok($empty)
        }
        fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
            Ok($empty)
        }
        fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok($null)
        }
        fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
            Ok($null)
        }
    };
}

/// Every item of a list read and dropped (it stands where something else was wanted).
fn drain_seq<'de, A: SeqAccess<'de>>(mut seq: A) -> Result<(), A::Error> {
    while seq.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}

/// Every entry of an object read and dropped (it stands where something else was wanted).
fn drain_map<'de, A: MapAccess<'de>>(mut map: A) -> Result<(), A::Error> {
    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}

/// Reads an object as `T` and anything else as `None`.
struct ObjVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjVisitor<T> {
    type Value = Option<T>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an object (or anything, read as nothing)")
    }

    nothing_for_scalars!(None);

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        drain_seq(seq)?;
        Ok(None)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(Some)
    }
}

/// Reads a list's items as `I`, null as `None`, and anything else as no items.
struct ListVisitor<I>(PhantomData<I>);

impl<'de, I: Deserialize<'de>> Visitor<'de> for ListVisitor<I> {
    type Value = Option<Vec<I>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a list (or anything, read as none)")
    }

    nothing_for_scalars!(Some(Vec::new()), None);

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(item) = seq.next_element()? {
            out.push(item);
        }
        Ok(Some(out))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        drain_map(map)?;
        Ok(Some(Vec::new()))
    }
}

/// Reads an object's entries whose values are objects, as `(name, T)` in the order sent; anything else as none.
struct EntriesVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for EntriesVisitor<T> {
    type Value = Vec<(String, T)>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an object of objects (or anything, read as none)")
    }

    nothing_for_scalars!(Vec::new());

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        drain_seq(seq)?;
        Ok(Vec::new())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::with_capacity(map.size_hint().unwrap_or(0));
        while let Some((key, value)) = map.next_entry::<String, Obj<T>>()? {
            if let Some(value) = value.0 {
                out.push((key, value));
            }
        }
        Ok(out)
    }
}

/// Field defaults other than zero, for `#[serde(default = "...")]`: the number `N`.
pub fn n<const N: i64>() -> i64 {
    N
}

/// The number `N` as a float (a float default such as a full stamina bar's 270).
pub fn f<const N: i64>() -> f64 {
    N as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Default, PartialEq, Deserialize)]
    #[serde(default)]
    struct Spot {
        #[serde(deserialize_with = "int")]
        x: i64,
        #[serde(deserialize_with = "text")]
        kind: String,
        #[serde(default = "n::<2>", deserialize_with = "int")]
        w: i64,
    }

    #[derive(Debug, Default, PartialEq, Deserialize)]
    #[serde(default)]
    struct Place {
        #[serde(deserialize_with = "flag")]
        farm: bool,
        #[serde(deserialize_with = "list")]
        spots: Vec<Spot>,
        #[serde(deserialize_with = "slots")]
        slots: Vec<Option<Spot>>,
        #[serde(deserialize_with = "opt")]
        bin: Option<Spot>,
        #[serde(deserialize_with = "nested")]
        home: Spot,
        #[serde(deserialize_with = "entries")]
        by_name: Vec<(String, Spot)>,
        #[serde(deserialize_with = "tiles")]
        grass: Vec<(i64, i64)>,
        #[serde(deserialize_with = "sent")]
        left_out: Option<Vec<Spot>>,
        #[serde(deserialize_with = "sent")]
        sent_empty: Option<Vec<Spot>>,
    }

    #[test]
    fn what_comes_in_another_shape_reads_as_a_default() {
        let p: Place = model(&json!({
            "farm": 1,
            "spots": [{"x": 2.7, "kind": 5}, null, 3, {"x": "4"}],
            "slots": [null, {"x": 1}],
            "bin": "none",
            "home": [1, 2],
            "by_name": {"a": {"x": 1, "w": 3}, "b": 7},
            "grass": [[1, 2], [3], "x", [4, 5, 6]],
            "left_out": null,
            "sent_empty": [],
            "extra": {"ignored": true}
        }));
        assert!(p.farm);
        assert_eq!(p.spots, vec![Spot { x: 2, kind: "5".into(), w: 2 }, Spot { x: 4, kind: String::new(), w: 2 }]);
        assert_eq!(p.slots, vec![None, Some(Spot { x: 1, kind: String::new(), w: 2 })]);
        assert_eq!(p.bin, None);
        assert_eq!(p.home, Spot::default());
        assert_eq!(p.by_name, vec![("a".to_string(), Spot { x: 1, kind: String::new(), w: 3 })]);
        assert_eq!(p.grass, vec![(1, 2), (4, 5)]);
        assert_eq!((p.left_out, p.sent_empty), (None, Some(Vec::new())), "a list left out is not an empty one");
        let table: Table<Spot> = model(&json!({"b": {"x": 1}, "a": {"x": 2}, "c": 3}));
        assert_eq!(table.0.iter().map(|(k, s)| (k.as_str(), s.x)).collect::<Vec<_>>(), vec![("b", 1), ("a", 2)], "in the order sent");
        // (nothing of the model's shape at all: the model's default)
        assert_eq!(model::<Place>(&json!(null)), Place::default());
        assert_eq!(model::<Place>(&json!("a place")), Place::default());
    }
}
