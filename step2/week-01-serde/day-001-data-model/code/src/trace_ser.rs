use serde::ser::{
    self, Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant,
    SerializeTuple, SerializeTupleStruct, SerializeTupleVariant, Serializer,
};
use std::fmt;

/// 轨迹事件：把 `serde::Serialize` 调用 Serde 数据模型的方法原样记录下来。
#[derive(Debug, Clone, PartialEq)]
pub enum TraceEvent {
    Bool(bool),
    I64(i64),
    U16(u16),
    U32(u32),
    U64(u64),
    F64(f64),
    Char(char),
    Str(String),
    Bytes(usize),
    None,
    Some,
    Unit,
    UnitStruct(&'static str),
    UnitVariant {
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
    },
    NewtypeStruct(&'static str),
    NewtypeVariant {
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
    },
    SeqStart(Option<usize>),
    SeqElement,
    SeqEnd,
    TupleStart(usize),
    TupleElement,
    TupleEnd,
    TupleStructStart {
        name: &'static str,
        len: usize,
    },
    TupleStructField,
    TupleStructEnd,
    TupleVariantStart {
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    },
    TupleVariantField,
    TupleVariantEnd,
    MapStart(Option<usize>),
    MapKey,
    MapValue,
    MapEnd,
    StructStart {
        name: &'static str,
        len: usize,
    },
    StructField(&'static str),
    StructEnd,
    StructVariantStart {
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    },
    StructVariantField(&'static str),
    StructVariantEnd,
}

impl fmt::Display for TraceEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(v) => write!(f, "serialize_bool({v})"),
            Self::I64(v) => write!(f, "serialize_i64({v})"),
            Self::U16(v) => write!(f, "serialize_u16({v})"),
            Self::U32(v) => write!(f, "serialize_u32({v})"),
            Self::U64(v) => write!(f, "serialize_u64({v})"),
            Self::F64(v) => write!(f, "serialize_f64({v})"),
            Self::Char(v) => write!(f, "serialize_char({v:?})"),
            Self::Str(v) => write!(f, "serialize_str({v:?})"),
            Self::Bytes(len) => write!(f, "serialize_bytes(len={len})"),
            Self::None => write!(f, "serialize_none()"),
            Self::Some => write!(f, "serialize_some(...)"),
            Self::Unit => write!(f, "serialize_unit()"),
            Self::UnitStruct(name) => write!(f, "serialize_unit_struct({name})"),
            Self::UnitVariant {
                name,
                variant_index,
                variant,
            } => write!(f, "serialize_unit_variant({name}#{variant_index}::{variant})"),
            Self::NewtypeStruct(name) => write!(f, "serialize_newtype_struct({name})"),
            Self::NewtypeVariant {
                name,
                variant_index,
                variant,
            } => write!(f, "serialize_newtype_variant({name}#{variant_index}::{variant})"),
            Self::SeqStart(len) => write!(f, "serialize_seq(len={len:?})"),
            Self::SeqElement => write!(f, "  seq.serialize_element"),
            Self::SeqEnd => write!(f, "seq.end()"),
            Self::TupleStart(len) => write!(f, "serialize_tuple(len={len})"),
            Self::TupleElement => write!(f, "  tuple.serialize_element"),
            Self::TupleEnd => write!(f, "tuple.end()"),
            Self::TupleStructStart { name, len } => {
                write!(f, "serialize_tuple_struct({name}, len={len})")
            }
            Self::TupleStructField => write!(f, "  tuple_struct.serialize_field"),
            Self::TupleStructEnd => write!(f, "tuple_struct.end()"),
            Self::TupleVariantStart {
                name,
                variant_index,
                variant,
                len,
            } => write!(
                f,
                "serialize_tuple_variant({name}#{variant_index}::{variant}, len={len})"
            ),
            Self::TupleVariantField => write!(f, "  tuple_variant.serialize_field"),
            Self::TupleVariantEnd => write!(f, "tuple_variant.end()"),
            Self::MapStart(len) => write!(f, "serialize_map(len={len:?})"),
            Self::MapKey => write!(f, "  map.serialize_key"),
            Self::MapValue => write!(f, "  map.serialize_value"),
            Self::MapEnd => write!(f, "map.end()"),
            Self::StructStart { name, len } => write!(f, "serialize_struct({name}, len={len})"),
            Self::StructField(key) => write!(f, "  struct.serialize_field({key})"),
            Self::StructEnd => write!(f, "struct.end()"),
            Self::StructVariantStart {
                name,
                variant_index,
                variant,
                len,
            } => write!(
                f,
                "serialize_struct_variant({name}#{variant_index}::{variant}, len={len})"
            ),
            Self::StructVariantField(key) => write!(f, "  struct_variant.serialize_field({key})"),
            Self::StructVariantEnd => write!(f, "struct_variant.end()"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceError(pub String);

impl fmt::Display for TraceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TraceError {}

impl ser::Error for TraceError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

/// 轨迹 Serializer：只记录调用序列，不做任何编码。
#[derive(Debug, Default)]
pub struct TraceSerializer {
    events: Vec<TraceEvent>,
}

impl TraceSerializer {
    pub fn record<T: Serialize>(value: &T) -> Result<Vec<TraceEvent>, TraceError> {
        let mut ser = Self::default();
        value.serialize(&mut ser)?;
        Ok(ser.events)
    }
}

impl<'a> Serializer for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn serialize_bool(self, v: bool) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::Bool(v));
        Ok(())
    }

    fn serialize_i8(self, v: i8) -> Result<(), Self::Error> {
        self.serialize_i64(i64::from(v))
    }

    fn serialize_i16(self, v: i16) -> Result<(), Self::Error> {
        self.serialize_i64(i64::from(v))
    }

    fn serialize_i32(self, v: i32) -> Result<(), Self::Error> {
        self.serialize_i64(i64::from(v))
    }

    fn serialize_i64(self, v: i64) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::I64(v));
        Ok(())
    }

    fn serialize_u8(self, v: u8) -> Result<(), Self::Error> {
        self.serialize_u64(u64::from(v))
    }

    fn serialize_u16(self, v: u16) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::U16(v));
        Ok(())
    }

    fn serialize_u32(self, v: u32) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::U32(v));
        Ok(())
    }

    fn serialize_u64(self, v: u64) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::U64(v));
        Ok(())
    }

    fn serialize_f32(self, v: f32) -> Result<(), Self::Error> {
        self.serialize_f64(f64::from(v))
    }

    fn serialize_f64(self, v: f64) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::F64(v));
        Ok(())
    }

    fn serialize_char(self, v: char) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::Char(v));
        Ok(())
    }

    fn serialize_str(self, v: &str) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::Str(v.to_string()));
        Ok(())
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::Bytes(v.len()));
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::None);
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::Some);
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::Unit);
        Ok(())
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::UnitStruct(name));
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
    ) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::UnitVariant {
            name,
            variant_index,
            variant,
        });
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::NewtypeStruct(name));
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::NewtypeVariant {
            name,
            variant_index,
            variant,
        });
        value.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        self.events.push(TraceEvent::SeqStart(len));
        Ok(self)
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        self.events.push(TraceEvent::TupleStart(len));
        Ok(self)
    }

    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        self.events.push(TraceEvent::TupleStructStart { name, len });
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        self.events.push(TraceEvent::TupleVariantStart {
            name,
            variant_index,
            variant,
            len,
        });
        Ok(self)
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        self.events.push(TraceEvent::MapStart(len));
        Ok(self)
    }

    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        self.events.push(TraceEvent::StructStart { name, len });
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        name: &'static str,
        variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        self.events.push(TraceEvent::StructVariantStart {
            name,
            variant_index,
            variant,
            len,
        });
        Ok(self)
    }
}

impl<'a> SerializeSeq for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::SeqElement);
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::SeqEnd);
        Ok(())
    }
}

impl<'a> SerializeTuple for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::TupleElement);
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::TupleEnd);
        Ok(())
    }
}

impl<'a> SerializeTupleStruct for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::TupleStructField);
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::TupleStructEnd);
        Ok(())
    }
}

impl<'a> SerializeTupleVariant for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::TupleVariantField);
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::TupleVariantEnd);
        Ok(())
    }
}

impl<'a> SerializeMap for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::MapKey);
        key.serialize(&mut **self)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::MapValue);
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::MapEnd);
        Ok(())
    }
}

impl<'a> SerializeStruct for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::StructField(key));
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::StructEnd);
        Ok(())
    }
}

impl<'a> SerializeStructVariant for &'a mut TraceSerializer {
    type Ok = ();
    type Error = TraceError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::StructVariantField(key));
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        self.events.push(TraceEvent::StructVariantEnd);
        Ok(())
    }
}
