use crate::error::{WireError, WireErrorKind};
use crate::wire::{BugMode, MAGIC, OPT_NONE, OPT_SOME, TraceEntry, VERSION, encode_varint};
use serde::ser::{
    Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

pub struct WireSerializer {
    out: Vec<u8>,
    trace: Vec<TraceEntry>,
    bug: BugMode,
}

impl WireSerializer {
    pub fn to_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, WireError> {
        let (bytes, _) = Self::to_bytes_with_trace(value, BugMode::None)?;
        Ok(bytes)
    }

    pub fn to_bytes_with_trace<T: Serialize>(
        value: &T,
        bug: BugMode,
    ) -> Result<(Vec<u8>, Vec<TraceEntry>), WireError> {
        let mut ser = Self {
            out: Vec::new(),
            trace: Vec::new(),
            bug,
        };
        ser.out.extend_from_slice(&MAGIC);
        ser.out.push(VERSION);
        value.serialize(&mut ser)?;
        Ok((ser.out, ser.trace))
    }

    fn note(&mut self, event: impl Into<String>) {
        self.trace.push(TraceEntry {
            offset: self.out.len(),
            event: event.into(),
        });
    }

    fn write_len(&mut self, len: usize) -> Result<(), WireError> {
        if len > crate::wire::MAX_LEN_BYTES {
            return Err(WireError::new(self.out.len(), WireErrorKind::LengthOverflow));
        }
        encode_varint(len as u64, &mut self.out);
        Ok(())
    }
}

impl<'a> Serializer for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn serialize_bool(self, v: bool) -> Result<(), Self::Error> {
        self.note(format!("bool({v})"));
        self.out.push(u8::from(v));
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
        self.note(format!("i64({v})"));
        self.out.extend_from_slice(&v.to_le_bytes());
        Ok(())
    }

    fn serialize_u8(self, v: u8) -> Result<(), Self::Error> {
        self.serialize_u64(u64::from(v))
    }

    fn serialize_u16(self, v: u16) -> Result<(), Self::Error> {
        self.note(format!("u16({v})"));
        self.out.extend_from_slice(&v.to_le_bytes());
        Ok(())
    }

    fn serialize_u32(self, v: u32) -> Result<(), Self::Error> {
        self.serialize_u64(u64::from(v))
    }

    fn serialize_u64(self, v: u64) -> Result<(), Self::Error> {
        self.note(format!("u64({v})"));
        encode_varint(v, &mut self.out);
        Ok(())
    }

    fn serialize_f32(self, v: f32) -> Result<(), Self::Error> {
        self.serialize_f64(f64::from(v))
    }

    fn serialize_f64(self, v: f64) -> Result<(), Self::Error> {
        self.note(format!("f64({v})"));
        self.out.extend_from_slice(&v.to_le_bytes());
        Ok(())
    }

    fn serialize_char(self, v: char) -> Result<(), Self::Error> {
        let mut buf = [0u8; 4];
        self.serialize_str(v.encode_utf8(&mut buf))
    }

    fn serialize_str(self, v: &str) -> Result<(), Self::Error> {
        self.note(format!("str(len={})", v.len()));
        self.write_len(v.len())?;
        self.out.extend_from_slice(v.as_bytes());
        Ok(())
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<(), Self::Error> {
        self.note(format!("bytes(len={})", v.len()));
        self.write_len(v.len())?;
        self.out.extend_from_slice(v);
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Self::Error> {
        let tag = if self.bug == BugMode::InvertedOptionTag {
            OPT_SOME
        } else {
            OPT_NONE
        };
        self.note(format!("option(tag={tag})"));
        self.out.push(tag);
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), Self::Error> {
        let tag = if self.bug == BugMode::InvertedOptionTag {
            OPT_NONE
        } else {
            OPT_SOME
        };
        self.note(format!("option(tag={tag})"));
        self.out.push(tag);
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Self::Error> {
        self.note("unit");
        Ok(())
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<(), Self::Error> {
        self.note(format!("unit_struct({name})"));
        Ok(())
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
    ) -> Result<(), Self::Error> {
        self.note(format!("variant({variant_index})"));
        encode_varint(u64::from(variant_index), &mut self.out);
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.note(format!("variant({variant_index})"));
        encode_varint(u64::from(variant_index), &mut self.out);
        value.serialize(self)
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        let len = len.ok_or_else(|| WireError::new(self.out.len(), WireErrorKind::MissingLength))?;
        self.note(format!("seq(len={len})"));
        self.write_len(len)?;
        Ok(self)
    }

    fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        self.note(format!("tuple(len={len})"));
        Ok(self)
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        self.note(format!("tuple(len={len})"));
        Ok(self)
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        self.note(format!("variant({variant_index})"));
        encode_varint(u64::from(variant_index), &mut self.out);
        self.note(format!("tuple(len={len})"));
        Ok(self)
    }

    fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        let len = len.ok_or_else(|| WireError::new(self.out.len(), WireErrorKind::MissingLength))?;
        self.note(format!("map(len={len})"));
        self.write_len(len)?;
        Ok(self)
    }

    fn serialize_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        self.note(format!("tuple(len={len})"));
        Ok(self)
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        self.note(format!("variant({variant_index})"));
        encode_varint(u64::from(variant_index), &mut self.out);
        self.note(format!("tuple(len={len})"));
        Ok(self)
    }
}

impl<'a> SerializeSeq for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<'a> SerializeTuple for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<'a> SerializeTupleStruct for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<'a> SerializeTupleVariant for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<'a> SerializeMap for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        key.serialize(&mut **self)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        value.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<'a> SerializeStruct for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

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

impl<'a> SerializeStructVariant for &'a mut WireSerializer {
    type Ok = ();
    type Error = WireError;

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


