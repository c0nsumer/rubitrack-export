//! NSKeyedArchiver archives.
//!
//! An archive is a property list with a flat `$objects` array and a `$top`
//! dictionary naming the root. Objects refer to each other by `UID`, an index
//! into `$objects`. The `plist` crate parses the property list. [`Obj`] is a
//! cursor into the object graph which follows the references as it's asked
//! for fields, so nothing is copied.

use std::io::Cursor;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use plist::{Dictionary, Value};

/// Seconds from the Unix epoch to 2001-01-01 00:00:00 UTC, where NSDate
/// counts from.
pub const NS_EPOCH: f64 = 978_307_200.0;

pub struct Archive {
    /// `$objects`: every archived object, by UID.
    objects: Vec<Value>,
    /// `$top`: the named roots.
    top: Dictionary,
}

impl Archive {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let plist = Value::from_reader(Cursor::new(data)).context("not a property list")?;
        let mut root = plist
            .into_dictionary()
            .context("not a keyed archive: the root isn't a dictionary")?;
        let objects = root
            .remove("$objects")
            .and_then(Value::into_array)
            .context("not a keyed archive: no $objects")?;
        let top = root
            .remove("$top")
            .and_then(Value::into_dictionary)
            .context("not a keyed archive: no $top")?;
        Ok(Self { objects, top })
    }

    /// The object stored under `key` in `$top`.
    pub fn root(&self, key: &str) -> Option<Obj<'_>> {
        self.top.get(key).and_then(|value| self.resolve(value))
    }

    /// Like [`Archive::root`], but an error names the missing key.
    pub fn require(&self, key: &str) -> Result<Obj<'_>> {
        self.root(key).with_context(|| format!("the archive has no `{key}`"))
    }

    /// Follow a UID, if that's what `value` is. `$null` is `None`.
    fn resolve<'a>(&'a self, value: &'a Value) -> Option<Obj<'a>> {
        let value = match value {
            Value::Uid(uid) => self.objects.get(usize::try_from(uid.get()).ok()?)?,
            other => other,
        };
        match value {
            Value::String(s) if s == "$null" => None,
            // A UID pointing at a UID isn't something the archiver writes.
            Value::Uid(_) => None,
            _ => Some(Obj { archive: self, value }),
        }
    }
}

/// One object in an archive.
#[derive(Clone, Copy)]
pub struct Obj<'a> {
    archive: &'a Archive,
    value: &'a Value,
}

impl<'a> Obj<'a> {
    /// A field of an archived object. `None` if it's absent or null.
    pub fn get(&self, key: &str) -> Option<Obj<'a>> {
        self.archive.resolve(self.value.as_dictionary()?.get(key)?)
    }

    /// A string, whether stored plainly or as an NSString object.
    pub fn as_str(&self) -> Option<&'a str> {
        match self.value {
            Value::String(s) => Some(s),
            Value::Dictionary(_) => self.get("NS.string")?.value.as_string(),
            _ => None,
        }
    }

    /// Bytes, whether stored plainly or as an NSData object.
    pub fn as_data(&self) -> Option<&'a [u8]> {
        match self.value {
            Value::Data(d) => Some(d),
            Value::Dictionary(_) => self.get("NS.data")?.value.as_data(),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self.value {
            Value::Real(v) => Some(*v),
            Value::Integer(v) => v.as_signed().map(|v| v as f64).or(v.as_unsigned().map(|v| v as f64)),
            // An NSDecimalNumber: a little-endian mantissa times a power of ten.
            Value::Dictionary(_) => {
                let mantissa = self.get("NS.mantissa")?.as_data()?;
                let exponent = self.get("NS.exponent")?.as_f64()?;
                let mantissa =
                    mantissa.iter().rev().fold(0.0, |value, byte| value * 256.0 + f64::from(*byte));
                let value = mantissa * 10f64.powf(exponent);
                let negative = self.get("NS.negative").is_some_and(|n| n.as_bool() == Some(true));
                Some(if negative { -value } else { value })
            }
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.value {
            Value::Boolean(b) => Some(*b),
            _ => self.as_f64().map(|v| v != 0.0),
        }
    }

    /// The number in field `key`, if it's there and finite.
    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key)?.as_f64().filter(|v| v.is_finite())
    }

    /// An NSDate, as seconds since the Unix epoch.
    pub fn as_unix_time(&self) -> Option<f64> {
        match self.value {
            Value::Date(date) => {
                let time = SystemTime::from(*date);
                Some(match time.duration_since(UNIX_EPOCH) {
                    Ok(after) => after.as_secs_f64(),
                    Err(before) => -before.duration().as_secs_f64(),
                })
            }
            Value::Dictionary(_) => {
                let seconds = self.get("NS.time")?.as_f64()?;
                seconds.is_finite().then_some(seconds + NS_EPOCH)
            }
            _ => None,
        }
    }

    /// The members of an NSArray or NSSet. Null members are left out.
    pub fn items(&self) -> Vec<Obj<'a>> {
        match self.value {
            Value::Array(items) => items.iter().filter_map(|v| self.archive.resolve(v)).collect(),
            Value::Dictionary(_) => self.get("NS.objects").map(|o| o.items()).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    /// The string field `key`, owned. Empty and blank strings are `None`.
    pub fn string(&self, key: &str) -> Option<String> {
        let s = self.get(key)?.as_str()?.trim();
        (!s.is_empty()).then(|| s.to_owned())
    }

    /// The list of strings in field `key`.
    pub fn strings(&self, key: &str) -> Vec<String> {
        self.get(key)
            .map(|list| {
                list.items()
                    .iter()
                    .filter_map(|o| o.as_str())
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{Arch, dict, int, null, to_bplist};

    fn sample() -> Vec<u8> {
        let mut a = Arch::new();
        let name = a.string("Trail bike, Zürich");
        let tags = [a.string("wet"), a.string(" "), a.string("night")];
        let tags = a.array(tags.to_vec());
        let when = a.date(100.0);
        let root = a.object(
            "Thing",
            vec![("name", name), ("tags", tags), ("when", when), ("count", int(3)), ("nothing", null())],
        );
        a.finish("thing", root)
    }

    #[test]
    fn follows_references() {
        let archive = Archive::parse(&sample()).unwrap();

        assert!(archive.root("other").is_none());
        let thing = archive.require("thing").unwrap();
        assert_eq!(thing.string("name").as_deref(), Some("Trail bike, Zürich"));
        assert_eq!(thing.strings("tags"), ["wet", "night"]);
        assert_eq!(thing.get("when").unwrap().as_unix_time(), Some(NS_EPOCH + 100.0));
        assert_eq!(thing.get("count").unwrap().as_f64(), Some(3.0));
        assert!(thing.get("nothing").is_none());
        assert!(thing.get("missing").is_none());
        assert!(thing.strings("missing").is_empty());
    }

    #[test]
    fn rejects_a_plain_plist() {
        let bytes = to_bplist(&dict(vec![("a", int(1))]));
        assert!(Archive::parse(&bytes).is_err());
    }

    #[test]
    fn rejects_damaged_files_without_panicking() {
        let good = sample();
        assert!(Archive::parse(b"").is_err());
        assert!(Archive::parse(b"bplist00 but not really").is_err());
        // Cut short, and with each byte in turn changed: an error is fine, a
        // panic or a hang is not.
        for len in 0..good.len() {
            let _ = Archive::parse(&good[..len]);
        }
        for i in 0..good.len() {
            for byte in [0x00, 0x5f, 0xaf, 0xdf, 0xff] {
                let mut bad = good.clone();
                bad[i] = byte;
                let _ = Archive::parse(&bad);
            }
        }
    }
}
