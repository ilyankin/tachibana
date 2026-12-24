//! An upper bound of the JSON size of a value, computed without formatting it.
//!
//! Formatting every response only to learn that it is far below the limit took a large share of a lookup.
use serde::ser::{self, Serialize};
use std::fmt;

/// At least the length of `value` in compact JSON; `None` when the value has a type that this module does not count.
pub(super) fn json_upper_bound(value: &impl Serialize) -> Option<usize> {
    let mut bound = Bound(0);
    value.serialize(&mut bound).ok()?;
    Some(bound.0)
}

/// Longest JSON number, literal or character: `f64` takes up to 24 bytes.
const SCALAR: usize = 26;
/// Longest escape of one byte: a control character becomes a backslash, `u` and four hexadecimal digits.
const ESCAPE: usize = 6;

struct Bound(usize);

impl Bound {
    fn add(&mut self, bytes: usize) -> Result<(), Unsupported> {
        self.0 = self.0.saturating_add(bytes);
        Ok(())
    }

    fn add_str(&mut self, text: &str) -> Result<(), Unsupported> {
        self.add(text.len().saturating_mul(ESCAPE).saturating_add(2))
    }

    /// The single-field object around the value of an enum variant: its key, braces and colon.
    fn add_variant(&mut self, name: &str) -> Result<(), Unsupported> {
        self.add_str(name)?;
        self.add(3)
    }
}

#[derive(Debug)]
struct Unsupported;

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the value has no size bound")
    }
}

impl std::error::Error for Unsupported {}

impl ser::Error for Unsupported {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self
    }
}

macro_rules! scalars {
    ($($method:ident: $type:ty),* $(,)?) => {
        $(fn $method(self, _: $type) -> Result<(), Unsupported> {
            self.add(SCALAR)
        })*
    };
}

impl ser::Serializer for &mut Bound {
    type Ok = ();
    type Error = Unsupported;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    scalars! {
        serialize_bool: bool,
        serialize_i8: i8,
        serialize_i16: i16,
        serialize_i32: i32,
        serialize_i64: i64,
        serialize_u8: u8,
        serialize_u16: u16,
        serialize_u32: u32,
        serialize_u64: u64,
        serialize_f32: f32,
        serialize_f64: f64,
        serialize_char: char,
    }

    fn serialize_str(self, value: &str) -> Result<(), Unsupported> {
        self.add_str(value)
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<(), Unsupported> {
        // An array of numbers up to 255, each with a comma.
        self.add(value.len().saturating_mul(4).saturating_add(2))
    }

    fn serialize_none(self) -> Result<(), Unsupported> {
        self.add(SCALAR)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), Unsupported> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Unsupported> {
        self.add(SCALAR)
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Unsupported> {
        self.add(SCALAR)
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), Unsupported> {
        self.add_str(variant)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<(), Unsupported> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), Unsupported> {
        self.add_variant(variant)?;
        value.serialize(self)
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self, Unsupported> {
        self.add(2)?;
        Ok(self)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, Unsupported> {
        self.add(2)?;
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Unsupported> {
        self.add(2)?;
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Self, Unsupported> {
        self.add_variant(variant)?;
        self.add(2)?;
        Ok(self)
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self, Unsupported> {
        self.add(2)?;
        Ok(self)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Unsupported> {
        self.add(2)?;
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Self, Unsupported> {
        self.add_variant(variant)?;
        self.add(2)?;
        Ok(self)
    }
}

macro_rules! elements {
    ($($trait:ident::$method:ident),* $(,)?) => {
        $(impl ser::$trait for &mut Bound {
            type Ok = ();
            type Error = Unsupported;

            fn $method<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Unsupported> {
                self.add(1)?;
                value.serialize(&mut **self)
            }

            fn end(self) -> Result<(), Unsupported> {
                Ok(())
            }
        })*
    };
}

elements! {
    SerializeSeq::serialize_element,
    SerializeTuple::serialize_element,
    SerializeTupleStruct::serialize_field,
    SerializeTupleVariant::serialize_field,
}

macro_rules! fields {
    ($($trait:ident),* $(,)?) => {
        $(impl ser::$trait for &mut Bound {
            type Ok = ();
            type Error = Unsupported;

            fn serialize_field<T: ?Sized + Serialize>(
                &mut self,
                key: &'static str,
                value: &T,
            ) -> Result<(), Unsupported> {
                // Colon and comma.
                self.add(2)?;
                self.add_str(key)?;
                value.serialize(&mut **self)
            }

            fn end(self) -> Result<(), Unsupported> {
                Ok(())
            }
        })*
    };
}

fields!(SerializeStruct, SerializeStructVariant);

impl ser::SerializeMap for &mut Bound {
    type Ok = ();
    type Error = Unsupported;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Unsupported> {
        // Colon, comma, and the quotes around a key that is a number.
        self.add(4)?;
        key.serialize(&mut **self)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Unsupported> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Unsupported> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::json_upper_bound;
    use serde::Serialize;
    use std::collections::BTreeMap;

    #[derive(Serialize)]
    enum Shape {
        Unit,
        Newtype(u8),
        Tuple(u8, bool),
        Struct { field: char },
    }

    #[derive(Serialize)]
    struct Everything<'a> {
        text: Vec<&'a str>,
        floats: [f64; 4],
        integers: (u64, i64, u8, i8),
        chars: Vec<char>,
        options: [Option<bool>; 3],
        unit: (),
        map: BTreeMap<i64, Vec<()>>,
        shapes: Vec<Shape>,
        raw: Box<serde_json::value::RawValue>,
    }

    fn assert_bounded(value: &impl Serialize) {
        let exact = serde_json::to_vec(value).unwrap().len();
        let bound = json_upper_bound(value).expect("a supported value");
        assert!(
            bound >= exact,
            "bound {bound} is below the exact size {exact}"
        );
    }

    #[test]
    fn bound_is_never_below_the_encoded_size() {
        let controls: String = (0..0x80_u8).map(char::from).collect();
        for value in [
            "",
            "\u{1}",
            "\"",
            "\\",
            "食べる",
            "🍡",
            "\u{2028}",
            &controls,
        ] {
            assert_bounded(&value);
            assert_bounded(&BTreeMap::from([(value, value)]));
        }
        for value in [
            0.0,
            -0.0,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            5e-324,
            -1.234_567_890_123_456_7e-300,
        ] {
            assert_bounded(&value);
        }
        assert_bounded(&[f32::MAX, f32::MIN_POSITIVE, f32::NAN]);
        assert_bounded(&Everything {
            text: vec!["\0\0\0", "a"],
            floats: [f64::MAX, f64::MIN, f64::NAN, 1e21],
            integers: (u64::MAX, i64::MIN, u8::MAX, i8::MIN),
            chars: vec!['\0', '"', '語', '🍡'],
            options: [None, Some(true), Some(false)],
            unit: (),
            map: BTreeMap::from([(i64::MIN, vec![(), ()]), (0, vec![])]),
            shapes: vec![
                Shape::Unit,
                Shape::Newtype(u8::MAX),
                Shape::Tuple(u8::MAX, false),
                Shape::Struct { field: '\0' },
            ],
            raw: serde_json::value::RawValue::from_string("[1,  {\"a\": null}]".into()).unwrap(),
        });
    }

    #[test]
    fn unsupported_values_have_no_bound() {
        assert_eq!(json_upper_bound(&u128::MAX), None);
    }
}
