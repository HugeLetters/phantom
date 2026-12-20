//! A map keyed by number, as a field of a tagged enum's case (#1328): `#[serde(with = "number_keys")]`.
//!
//! JSON writes a map's keys as strings. serde reads a number key back from one only when it reads
//! the JSON itself; a tagged enum (`#[serde(tag = …)]`) first keeps its fields to find its tag, and
//! reads them from what it kept, where a key is a string a number won't take (serde-rs/serde#1183).
//! So a key here is taken as a number or as the string of one. It's written as serde writes it.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::str::FromStr;

use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};

pub fn serialize<K: Serialize, V: Serialize, S: Serializer>(map: &BTreeMap<K, V>, serializer: S) -> Result<S::Ok, S::Error> {
    map.serialize(serializer)
}

pub fn deserialize<'de, K, V, D>(deserializer: D) -> Result<BTreeMap<K, V>, D::Error>
where
    K: Ord + FromStr + TryFrom<u64>,
    V: Deserialize<'de>,
    D: Deserializer<'de>,
{
    let map = BTreeMap::<Key<K>, V>::deserialize(deserializer)?;
    Ok(map.into_iter().map(|(Key(key), value)| (key, value)).collect())
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key<K>(K);

impl<'de, K: FromStr + TryFrom<u64>> Deserialize<'de> for Key<K> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Number<K>(PhantomData<K>);

        impl<K: FromStr + TryFrom<u64>> Visitor<'_> for Number<K> {
            type Value = Key<K>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a number, or a string of one")
            }

            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Self::Value, E> {
                K::try_from(n).map(Key).map_err(|_| E::invalid_value(de::Unexpected::Unsigned(n), &self))
            }

            fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
                s.parse().map(Key).map_err(|_| E::invalid_value(de::Unexpected::Str(s), &self))
            }
        }

        deserializer.deserialize_any(Number(PhantomData))
    }
}
