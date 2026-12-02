//! Reading a settings file that may be wrong. Settings are the defaults plus whatever the file
//! overrides; a value that doesn't decode counts as missing, and its field's name is reported so a
//! client can say so. Shared by `settings.json` (service) and `gui.json` (GUI). Pure: reading and
//! writing the files is [`crate::files`].

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// What a file said: the settings, and the fields that were reset to their defaults.
#[derive(Debug, PartialEq)]
pub struct Decoded<T> {
    pub value: T,
    pub reset: Vec<String>,
}

/// `bytes` as a `T` (every field of which must serialize, `None` as null, and decode alone), field
/// by field: a field that doesn't decode is skipped and named in `reset`, unknown fields are
/// ignored. Something that isn't a JSON object resets every field. `internal` names the fields
/// Phantom keeps for itself rather than a person setting them: they're reset like the others but
/// never named, so they don't reach a notice.
pub fn decode<T: Default + Serialize + DeserializeOwned>(bytes: &[u8], internal: &[&str]) -> Decoded<T> {
    let mut fields = match serde_json::to_value(T::default()) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    let Ok(Value::Object(file)) = serde_json::from_slice(bytes) else {
        let reset = fields.keys().filter(|name| !internal.contains(&name.as_str())).cloned().collect();
        return Decoded { value: T::default(), reset };
    };
    let mut reset = Vec::new();
    for (name, value) in file {
        let before = fields.insert(name.clone(), value);
        if serde_json::from_value::<T>(Value::Object(fields.clone())).is_err() {
            match before {
                Some(before) => fields.insert(name.clone(), before),
                None => fields.remove(&name),
            };
            if !internal.contains(&name.as_str()) {
                reset.push(name);
            }
        }
    }
    Decoded { value: serde_json::from_value(Value::Object(fields)).unwrap_or_default(), reset }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde::Deserialize;

    use super::*;

    #[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
    #[serde(default)]
    struct Sample {
        port: u16,
        upnp: bool,
        name: String,
        folder: Option<String>,
    }

    impl Default for Sample {
        fn default() -> Self {
            Self { port: 7, upnp: true, name: "x".into(), folder: None }
        }
    }

    const FIELDS: [&str; 4] = ["port", "upnp", "name", "folder"];
    /// Not set by a person: reset silently.
    const INTERNAL: [&str; 1] = ["name"];

    fn sample() -> impl Strategy<Value = Sample> {
        (any::<u16>(), any::<bool>(), ".*", proptest::option::of(".*")).prop_map(|(port, upnp, name, folder)| Sample {
            port,
            upnp,
            name,
            folder,
        })
    }

    /// JSON no `Sample` field accepts: not a number, bool, string or null.
    fn invalid() -> impl Strategy<Value = Value> {
        prop_oneof![
            Just(Value::Array(vec![])),
            Just(Value::Object(Map::new())),
            any::<Vec<u8>>().prop_map(|v| Value::Array(v.into_iter().map(Into::into).collect())),
        ]
    }

    fn json(value: &Value) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }

    proptest! {
        #[test]
        fn encoding_then_decoding_gives_the_value_back(s in sample()) {
            let d = decode::<Sample>(&serde_json::to_vec(&s).unwrap(), &INTERNAL);
            prop_assert_eq!(d, Decoded { value: s, reset: vec![] });
        }

        #[test]
        fn invalid_fields_are_reset_and_named_and_the_rest_kept(
            s in sample(),
            bad in proptest::collection::btree_map(proptest::sample::select(FIELDS.to_vec()), invalid(), 0..=4),
        ) {
            let mut file = serde_json::to_value(&s).unwrap();
            for (name, value) in &bad {
                file[*name] = value.clone();
            }
            let d = decode::<Sample>(&json(&file), &INTERNAL);
            let mut expected = s.clone();
            let defaults = Sample::default();
            for name in bad.keys() {
                match *name {
                    "port" => expected.port = defaults.port,
                    "upnp" => expected.upnp = defaults.upnp,
                    "name" => expected.name = defaults.name.clone(),
                    _ => expected.folder = defaults.folder.clone(),
                }
            }
            let mut reset = d.reset.clone();
            reset.sort();
            let mut names: Vec<String> = bad.keys().filter(|n| !INTERNAL.contains(n)).map(|n| n.to_string()).collect();
            names.sort();
            prop_assert_eq!(reset, names);
            prop_assert_eq!(d.value, expected);
        }

        #[test]
        fn unknown_fields_are_ignored(s in sample(), extra in "[a-z]{8,12}", value in any::<i64>()) {
            let mut file = serde_json::to_value(&s).unwrap();
            file[extra] = value.into();
            prop_assert_eq!(decode::<Sample>(&json(&file), &INTERNAL), Decoded { value: s, reset: vec![] });
        }

        #[test]
        fn what_isnt_a_json_object_gives_the_defaults_and_resets_everything(
            bytes in any::<Vec<u8>>().prop_filter("not an object", |b| !matches!(serde_json::from_slice(b), Ok(Value::Object(_)))),
        ) {
            let d = decode::<Sample>(&bytes, &INTERNAL);
            prop_assert_eq!(d.value, Sample::default());
            prop_assert_eq!(d.reset, vec!["folder", "port", "upnp"]);
        }
    }
}
