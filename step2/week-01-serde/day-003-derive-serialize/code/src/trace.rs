use serde::ser::{self, Serialize, SerializeStruct, Serializer};
use std::fmt;

/// 只记录结构体字段级调用，突出 `len`、`serialize_field` 与 `skip_field` 的差异。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructCall {
    Begin { name: &'static str, len: usize },
    SerializeField { key: &'static str, value: String },
    SkipField { key: &'static str },
    End,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordError(pub String);

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RecordError {}

impl ser::Error for RecordError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self(msg.to_string())
    }
}

#[derive(Debug, Default)]
pub struct StructTraceRecorder {
    calls: Vec<StructCall>,
}

impl StructTraceRecorder {
    pub fn record<T: Serialize>(value: &T) -> Result<Vec<StructCall>, RecordError> {
        let mut rec = Self::default();
        value.serialize(&mut rec)?;
        Ok(rec.calls)
    }
}

impl<'a> Serializer for &'a mut StructTraceRecorder {
    type Ok = ();
    type Error = RecordError;

    type SerializeSeq = ser::Impossible<(), RecordError>;
    type SerializeTuple = ser::Impossible<(), RecordError>;
    type SerializeTupleStruct = ser::Impossible<(), RecordError>;
    type SerializeTupleVariant = ser::Impossible<(), RecordError>;
    type SerializeMap = ser::Impossible<(), RecordError>;
    type SerializeStruct = Self;
    type SerializeStructVariant = ser::Impossible<(), RecordError>;

    fn serialize_bool(self, _v: bool) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i8(self, _v: i8) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i16(self, _v: i16) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i32(self, _v: i32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_i64(self, _v: i64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u8(self, _v: u8) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u16(self, _v: u16) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u32(self, _v: u32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_u64(self, _v: u64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_f32(self, _v: f32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_f64(self, _v: f64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_char(self, _v: char) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_str(self, _v: &str) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_bytes(self, _v: &[u8]) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), Self::Error> {
        value.serialize(self)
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
        _variant_index: u32,
        _variant: &'static str,
    ) -> Result<(), Self::Error> {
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
        _variant_index: u32,
        _variant: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        value.serialize(self)
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(RecordError("unexpected seq".into()))
    }
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(RecordError("unexpected tuple".into()))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(RecordError("unexpected tuple_struct".into()))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(RecordError("unexpected tuple_variant".into()))
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Err(RecordError("unexpected map".into()))
    }
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        self.calls.push(StructCall::Begin { name, len });
        Ok(self)
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(RecordError("unexpected struct_variant".into()))
    }
}

impl<'a> SerializeStruct for &'a mut StructTraceRecorder {
    type Ok = ();
    type Error = RecordError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        let json = serde_json::to_string(value).map_err(|e| RecordError(e.to_string()))?;
        self.calls
            .push(StructCall::SerializeField { key, value: json });
        Ok(())
    }

    fn skip_field(&mut self, key: &'static str) -> Result<(), Self::Error> {
        self.calls.push(StructCall::SkipField { key });
        Ok(())
    }

    fn end(self) -> Result<(), Self::Error> {
        self.calls.push(StructCall::End);
        Ok(())
    }
}
