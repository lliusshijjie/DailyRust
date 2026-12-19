//! 纯 `no_std` + 无 `alloc` 的 `serde_core` 示例：
//! 不依赖 `serde`、`serde_derive` 或堆分配，即可完成定长缓冲序列化与反序列化。

use core::fmt;
use serde_core::de::{self, Deserialize, Deserializer, SeqAccess, Visitor};
use serde_core::ser::{self, Impossible, Serialize, SerializeStruct, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorSample {
    pub sensor_id: u16,
    pub reading_mv: i32,
    pub ok: bool,
}

impl Serialize for SensorSample {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut st = serializer.serialize_struct("SensorSample", 3)?;
        st.serialize_field("sensor_id", &self.sensor_id)?;
        st.serialize_field("reading_mv", &self.reading_mv)?;
        st.serialize_field("ok", &self.ok)?;
        st.end()
    }
}

impl<'de> Deserialize<'de> for SensorSample {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SampleVisitor;

        impl<'de> Visitor<'de> for SampleVisitor {
            type Value = SensorSample;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a 3-field SensorSample sequence")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let sensor_id = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let reading_mv = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let ok = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::invalid_length(2, &self))?;
                Ok(SensorSample {
                    sensor_id,
                    reading_mv,
                    ok,
                })
            }
        }

        const FIELDS: &[&str] = &["sensor_id", "reading_mv", "ok"];
        deserializer.deserialize_struct("SensorSample", FIELDS, SampleVisitor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoStdError {
    BufferFull,
    UnexpectedEof,
    InvalidBool(u8),
    Unsupported,
    Custom,
}

impl fmt::Display for NoStdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BufferFull => f.write_str("fixed buffer full"),
            Self::UnexpectedEof => f.write_str("unexpected EOF"),
            Self::InvalidBool(b) => write!(f, "invalid bool tag: {b}"),
            Self::Unsupported => f.write_str("unsupported data model type"),
            Self::Custom => f.write_str("serde custom error"),
        }
    }
}

impl core::error::Error for NoStdError {}

impl ser::Error for NoStdError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self::Custom
    }
}

impl de::Error for NoStdError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self::Custom
    }
}

/// 固定容量缓冲区 Serializer（零堆分配）。
pub struct FixedBufSerializer<const N: usize> {
    buf: [u8; N],
    pos: usize,
}

impl<const N: usize> FixedBufSerializer<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0u8; N],
            pos: 0,
        }
    }

    pub fn encode<T: Serialize>(value: &T) -> Result<([u8; N], usize), NoStdError> {
        let mut ser = Self::new();
        value.serialize(&mut ser)?;
        Ok((ser.buf, ser.pos))
    }

    fn push_slice(&mut self, bytes: &[u8]) -> Result<(), NoStdError> {
        let end = self.pos.checked_add(bytes.len()).ok_or(NoStdError::BufferFull)?;
        if end > N {
            return Err(NoStdError::BufferFull);
        }
        self.buf[self.pos..end].copy_from_slice(bytes);
        self.pos = end;
        Ok(())
    }
}

impl<const N: usize> Default for FixedBufSerializer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a, const N: usize> Serializer for &'a mut FixedBufSerializer<N> {
    type Ok = ();
    type Error = NoStdError;
    type SerializeSeq = Impossible<(), NoStdError>;
    type SerializeTuple = Impossible<(), NoStdError>;
    type SerializeTupleStruct = Impossible<(), NoStdError>;
    type SerializeTupleVariant = Impossible<(), NoStdError>;
    type SerializeMap = Impossible<(), NoStdError>;
    type SerializeStruct = Self;
    type SerializeStructVariant = Impossible<(), NoStdError>;

    fn serialize_bool(self, v: bool) -> Result<(), Self::Error> {
        self.push_slice(&[u8::from(v)])
    }
    fn serialize_i8(self, v: i8) -> Result<(), Self::Error> {
        self.push_slice(&[v as u8])
    }
    fn serialize_i16(self, v: i16) -> Result<(), Self::Error> {
        self.push_slice(&v.to_le_bytes())
    }
    fn serialize_i32(self, v: i32) -> Result<(), Self::Error> {
        self.push_slice(&v.to_le_bytes())
    }
    fn serialize_i64(self, v: i64) -> Result<(), Self::Error> {
        self.push_slice(&v.to_le_bytes())
    }
    fn serialize_u8(self, v: u8) -> Result<(), Self::Error> {
        self.push_slice(&[v])
    }
    fn serialize_u16(self, v: u16) -> Result<(), Self::Error> {
        self.push_slice(&v.to_le_bytes())
    }
    fn serialize_u32(self, v: u32) -> Result<(), Self::Error> {
        self.push_slice(&v.to_le_bytes())
    }
    fn serialize_u64(self, v: u64) -> Result<(), Self::Error> {
        self.push_slice(&v.to_le_bytes())
    }
    fn serialize_f32(self, _v: f32) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_f64(self, _v: f64) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_char(self, _v: char) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_str(self, _v: &str) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_bytes(self, _v: &[u8]) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_none(self) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, _v: &T) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_unit(self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _idx: u32,
        _variant: &'static str,
    ) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        v: &T,
    ) -> Result<(), Self::Error> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _idx: u32,
        _variant: &'static str,
        _v: &T,
    ) -> Result<(), Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _idx: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(self)
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _idx: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    /// 纯 `no_std`（未启用 `alloc` / `std`）下 `serde_core::Serializer` 没有默认实现，
    /// 必须显式提供 `collect_str`。
    fn collect_str<T: ?Sized + fmt::Display>(self, _value: &T) -> Result<Self::Ok, Self::Error> {
        Err(NoStdError::Unsupported)
    }
}

impl<'a, const N: usize> SerializeStruct for &'a mut FixedBufSerializer<N> {
    type Ok = ();
    type Error = NoStdError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        _key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// 对应的 `no_std` 切片 Deserializer。
pub struct SliceDeserializer<'de> {
    input: &'de [u8],
}

impl<'de> SliceDeserializer<'de> {
    pub fn decode<T: Deserialize<'de>>(bytes: &'de [u8]) -> Result<T, NoStdError> {
        let mut de = Self { input: bytes };
        T::deserialize(&mut de)
    }

    fn take(&mut self, n: usize) -> Result<&'de [u8], NoStdError> {
        if self.input.len() < n {
            return Err(NoStdError::UnexpectedEof);
        }
        let (head, tail) = self.input.split_at(n);
        self.input = tail;
        Ok(head)
    }
}

struct FixedSeq<'a, 'de> {
    de: &'a mut SliceDeserializer<'de>,
    remaining: usize,
}

impl<'de> SeqAccess<'de> for FixedSeq<'_, 'de> {
    type Error = NoStdError;

    fn next_element_seed<T: de::DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        seed.deserialize(&mut *self.de).map(Some)
    }
}

impl<'de> Deserializer<'de> for &mut SliceDeserializer<'de> {
    type Error = NoStdError;

    fn deserialize_any<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_bool<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        match self.take(1)?[0] {
            0 => v.visit_bool(false),
            1 => v.visit_bool(true),
            b => Err(NoStdError::InvalidBool(b)),
        }
    }
    fn deserialize_i8<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        v.visit_i8(self.take(1)?[0] as i8)
    }
    fn deserialize_i16<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        let b: [u8; 2] = self.take(2)?.try_into().map_err(|_| NoStdError::UnexpectedEof)?;
        v.visit_i16(i16::from_le_bytes(b))
    }
    fn deserialize_i32<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| NoStdError::UnexpectedEof)?;
        v.visit_i32(i32::from_le_bytes(b))
    }
    fn deserialize_i64<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        let b: [u8; 8] = self.take(8)?.try_into().map_err(|_| NoStdError::UnexpectedEof)?;
        v.visit_i64(i64::from_le_bytes(b))
    }
    fn deserialize_u8<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        v.visit_u8(self.take(1)?[0])
    }
    fn deserialize_u16<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        let b: [u8; 2] = self.take(2)?.try_into().map_err(|_| NoStdError::UnexpectedEof)?;
        v.visit_u16(u16::from_le_bytes(b))
    }
    fn deserialize_u32<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        let b: [u8; 4] = self.take(4)?.try_into().map_err(|_| NoStdError::UnexpectedEof)?;
        v.visit_u32(u32::from_le_bytes(b))
    }
    fn deserialize_u64<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        let b: [u8; 8] = self.take(8)?.try_into().map_err(|_| NoStdError::UnexpectedEof)?;
        v.visit_u64(u64::from_le_bytes(b))
    }
    fn deserialize_f32<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_f64<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_char<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_str<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_string<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_bytes<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_option<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_unit<V: Visitor<'de>>(self, v: V) -> Result<V::Value, Self::Error> {
        v.visit_unit()
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        v: V,
    ) -> Result<V::Value, Self::Error> {
        v.visit_unit()
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        v: V,
    ) -> Result<V::Value, Self::Error> {
        v.visit_newtype_struct(self)
    }
    fn deserialize_seq<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        v: V,
    ) -> Result<V::Value, Self::Error> {
        v.visit_seq(FixedSeq {
            de: self,
            remaining: len,
        })
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        len: usize,
        v: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_tuple(len, v)
    }
    fn deserialize_map<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        v: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_tuple(fields.len(), v)
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        _v: V,
    ) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_identifier<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(self, _v: V) -> Result<V::Value, Self::Error> {
        Err(NoStdError::Unsupported)
    }
}
