use crate::error::{WireError, WireErrorKind};
use crate::wire::{BugMode, MAGIC, MAX_LEN_BYTES, OPT_NONE, OPT_SOME, TraceEntry, VERSION};
use serde::de::{
    Deserialize, DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};

pub struct WireDeserializer<'de> {
    input: &'de [u8],
    pos: usize,
    trace: Vec<TraceEntry>,
    bug: BugMode,
}

impl<'de> WireDeserializer<'de> {
    pub fn from_bytes<T: Deserialize<'de>>(bytes: &'de [u8]) -> Result<T, WireError> {
        let (value, _) = Self::from_bytes_with_trace(bytes, BugMode::None)?;
        Ok(value)
    }

    pub fn from_bytes_with_trace<T: Deserialize<'de>>(
        bytes: &'de [u8],
        bug: BugMode,
    ) -> Result<(T, Vec<TraceEntry>), WireError> {
        let mut de = Self {
            input: bytes,
            pos: 0,
            trace: Vec::new(),
            bug,
        };
        let magic = de.take(2)?;
        if magic != MAGIC {
            return Err(WireError::new(0, WireErrorKind::BadMagic));
        }
        let version = de.read_u8()?;
        if version != VERSION {
            return Err(WireError::new(2, WireErrorKind::UnsupportedVersion(version)));
        }

        let value = T::deserialize(&mut de)?;
        if de.bug != BugMode::SkipTrailingCheck && de.pos != de.input.len() {
            return Err(WireError::new(
                de.pos,
                WireErrorKind::TrailingBytes(de.input.len() - de.pos),
            ));
        }
        Ok((value, de.trace))
    }

    fn note(&mut self, event: impl Into<String>) {
        self.trace.push(TraceEntry {
            offset: self.pos,
            event: event.into(),
        });
    }

    fn take(&mut self, n: usize) -> Result<&'de [u8], WireError> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| WireError::new(self.pos, WireErrorKind::LengthOverflow))?;
        if end > self.input.len() {
            return Err(WireError::new(self.pos, WireErrorKind::UnexpectedEof));
        }
        let slice = &self.input[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, WireError> {
        let b: [u8; 2] = self
            .take(2)?
            .try_into()
            .map_err(|_| WireError::new(self.pos, WireErrorKind::UnexpectedEof))?;
        Ok(u16::from_le_bytes(b))
    }

    fn read_u64_le(&mut self) -> Result<u64, WireError> {
        let b: [u8; 8] = self
            .take(8)?
            .try_into()
            .map_err(|_| WireError::new(self.pos, WireErrorKind::UnexpectedEof))?;
        Ok(u64::from_le_bytes(b))
    }

    fn read_varint(&mut self) -> Result<u64, WireError> {
        let start = self.pos;
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            if shift >= 64 {
                return Err(WireError::new(start, WireErrorKind::VarintOverflow));
            }
            let byte = self.read_u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
        }
    }

    fn read_len(&mut self) -> Result<usize, WireError> {
        let start = self.pos;
        let raw = self.read_varint()?;
        let len = usize::try_from(raw)
            .map_err(|_| WireError::new(start, WireErrorKind::LengthOverflow))?;
        if len > MAX_LEN_BYTES {
            return Err(WireError::new(start, WireErrorKind::LengthOverflow));
        }
        Ok(len)
    }
}

struct WireSeq<'a, 'de> {
    de: &'a mut WireDeserializer<'de>,
    remaining: usize,
}

impl<'de> SeqAccess<'de> for WireSeq<'_, 'de> {
    type Error = WireError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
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

impl<'de> MapAccess<'de> for WireSeq<'_, 'de> {
    type Error = WireError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        if self.remaining == 0 {
            return Ok(None);
        }
        self.remaining -= 1;
        seed.deserialize(&mut *self.de).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        seed.deserialize(&mut *self.de)
    }
}

impl<'de> EnumAccess<'de> for &mut WireDeserializer<'de> {
    type Error = WireError;
    type Variant = Self;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), Self::Error> {
        let start = self.pos;
        let raw = self.read_varint()?;
        let index = u32::try_from(raw)
            .map_err(|_| WireError::new(start, WireErrorKind::VarintOverflow))?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("variant({index})"),
        });
        let value = seed.deserialize(index.into_deserializer())?;
        Ok((value, self))
    }
}

impl<'de> VariantAccess<'de> for &mut WireDeserializer<'de> {
    type Error = WireError;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Self::Error> {
        seed.deserialize(self)
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_tuple(len, visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_tuple(fields.len(), visitor)
    }
}

impl<'de> Deserializer<'de> for &mut WireDeserializer<'de> {
    type Error = WireError;

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        Err(WireError::new(self.pos, WireErrorKind::NonSelfDescribing))
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let b = self.read_u8()?;
        let value = match b {
            0 => false,
            1 => true,
            _ => return Err(WireError::new(start, WireErrorKind::InvalidBool(b))),
        };
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("bool({value})"),
        });
        visitor.visit_bool(value)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = self.read_u64_le()? as i8;
        visitor.visit_i8(v)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = self.read_u64_le()? as i16;
        visitor.visit_i16(v)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = self.read_u64_le()? as i32;
        visitor.visit_i32(v)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let v = self.read_u64_le()? as i64;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("i64({v})"),
        });
        visitor.visit_i64(v)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u8(self.read_varint()? as u8)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let v = self.read_u16()?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("u16({v})"),
        });
        visitor.visit_u16(v)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u32(self.read_varint()? as u32)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let v = self.read_varint()?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("u64({v})"),
        });
        visitor.visit_u64(v)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_f32(f64::from_bits(self.read_u64_le()?) as f32)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let v = f64::from_bits(self.read_u64_le()?);
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("f64({v})"),
        });
        visitor.visit_f64(v)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let len = self.read_len()?;
        let bytes = self.take(len)?;
        let s = std::str::from_utf8(bytes)
            .map_err(|_| WireError::new(start, WireErrorKind::InvalidUtf8))?;
        let mut chars = s.chars();
        let ch = chars
            .next()
            .ok_or_else(|| WireError::new(start, WireErrorKind::UnexpectedEof))?;
        visitor.visit_char(ch)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let len = self.read_len()?;
        let bytes = self.take(len)?;
        let s = std::str::from_utf8(bytes)
            .map_err(|_| WireError::new(start, WireErrorKind::InvalidUtf8))?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("str(len={len})"),
        });
        // 零拷贝：直接把输入缓冲切片交给 Visitor。
        visitor.visit_borrowed_str(s)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let len = self.read_len()?;
        let bytes = self.take(len)?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("bytes(len={len})"),
        });
        visitor.visit_borrowed_bytes(bytes)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.deserialize_bytes(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let tag = self.read_u8()?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("option(tag={tag})"),
        });
        match tag {
            OPT_NONE => visitor.visit_none(),
            OPT_SOME => visitor.visit_some(self),
            other => Err(WireError::new(start, WireErrorKind::InvalidOptionTag(other))),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.note("unit");
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.note(format!("unit_struct({name})"));
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let remaining = self.read_len()?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("seq(len={remaining})"),
        });
        visitor.visit_seq(WireSeq {
            de: self,
            remaining,
        })
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.note(format!("tuple(len={len})"));
        visitor.visit_seq(WireSeq {
            de: self,
            remaining: len,
        })
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_tuple(len, visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let start = self.pos;
        let remaining = self.read_len()?;
        self.trace.push(TraceEntry {
            offset: start,
            event: format!("map(len={remaining})"),
        });
        visitor.visit_map(WireSeq {
            de: self,
            remaining,
        })
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_tuple(fields.len(), visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_enum(self)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        Err(WireError::new(self.pos, WireErrorKind::NonSelfDescribing))
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        Err(WireError::new(self.pos, WireErrorKind::NonSelfDescribing))
    }
}
