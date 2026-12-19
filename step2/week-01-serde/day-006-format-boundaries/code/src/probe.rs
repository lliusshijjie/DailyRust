use serde::de::{Deserialize, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, Visitor};
use std::cell::Cell;

/// 反序列化调用计数：不依赖全局分配器即可确定性对比 `direct` 与 `flatten` 的路径差异。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeCallStats {
    pub deserialize_struct: usize,
    pub deserialize_map: usize,
    pub deserialize_any: usize,
    pub deserialize_identifier: usize,
    pub deserialize_string: usize,
    pub deserialize_str: usize,
    pub deserialize_ignored_any: usize,
}

pub struct CountingDeserializer<'a, D> {
    inner: D,
    stats: &'a Cell<DeCallStats>,
}

impl<'a, D> CountingDeserializer<'a, D> {
    pub fn new(inner: D, stats: &'a Cell<DeCallStats>) -> Self {
        Self { inner, stats }
    }

    fn bump(&self, f: impl FnOnce(&mut DeCallStats)) {
        let mut s = self.stats.get();
        f(&mut s);
        self.stats.set(s);
    }
}

pub fn count_de_calls<T: for<'de> Deserialize<'de>>(json: &str) -> Result<(T, DeCallStats), serde_json::Error> {
    let stats = Cell::new(DeCallStats::default());
    let mut inner = serde_json::Deserializer::from_str(json);
    let value = T::deserialize(CountingDeserializer::new(&mut inner, &stats))?;
    Ok((value, stats.get()))
}

struct CountingMap<'a, M> {
    inner: M,
    stats: &'a Cell<DeCallStats>,
}

impl<'de, M: MapAccess<'de>> MapAccess<'de> for CountingMap<'_, M> {
    type Error = M::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        self.inner.next_key_seed(CountingSeed {
            inner: seed,
            stats: self.stats,
        })
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.next_value_seed(CountingSeed {
            inner: seed,
            stats: self.stats,
        })
    }
}

struct CountingSeq<'a, S> {
    inner: S,
    stats: &'a Cell<DeCallStats>,
}

impl<'de, S: SeqAccess<'de>> SeqAccess<'de> for CountingSeq<'_, S> {
    type Error = S::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        self.inner.next_element_seed(CountingSeed {
            inner: seed,
            stats: self.stats,
        })
    }
}

struct CountingSeed<'a, S> {
    inner: S,
    stats: &'a Cell<DeCallStats>,
}

impl<'de, S: DeserializeSeed<'de>> DeserializeSeed<'de> for CountingSeed<'_, S> {
    type Value = S::Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        self.inner
            .deserialize(CountingDeserializer::new(deserializer, self.stats))
    }
}

struct CountingVisitor<'a, V> {
    inner: V,
    stats: &'a Cell<DeCallStats>,
}

macro_rules! forward_visit {
    ($($fn:ident($ty:ty)),* $(,)?) => {
        $(
            fn $fn<E: serde::de::Error>(self, v: $ty) -> Result<Self::Value, E> {
                self.inner.$fn(v)
            }
        )*
    };
}

impl<'de, V: Visitor<'de>> Visitor<'de> for CountingVisitor<'_, V> {
    type Value = V::Value;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.inner.expecting(formatter)
    }

    forward_visit!(
        visit_bool(bool),
        visit_i8(i8),
        visit_i16(i16),
        visit_i32(i32),
        visit_i64(i64),
        visit_u8(u8),
        visit_u16(u16),
        visit_u32(u32),
        visit_u64(u64),
        visit_f32(f32),
        visit_f64(f64),
        visit_char(char),
        visit_str(&str),
        visit_string(String),
        visit_bytes(&[u8]),
        visit_byte_buf(Vec<u8>),
    );

    fn visit_borrowed_str<E: serde::de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
        self.inner.visit_borrowed_str(v)
    }

    fn visit_borrowed_bytes<E: serde::de::Error>(self, v: &'de [u8]) -> Result<Self::Value, E> {
        self.inner.visit_borrowed_bytes(v)
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        self.inner.visit_none()
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        self.inner
            .visit_some(CountingDeserializer::new(deserializer, self.stats))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        self.inner.visit_unit()
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        self.inner
            .visit_newtype_struct(CountingDeserializer::new(deserializer, self.stats))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        self.inner.visit_seq(CountingSeq {
            inner: seq,
            stats: self.stats,
        })
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        self.inner.visit_map(CountingMap {
            inner: map,
            stats: self.stats,
        })
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<Self::Value, A::Error> {
        self.inner.visit_enum(data)
    }
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for CountingDeserializer<'_, D> {
    type Error = D::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_any += 1);
        self.inner.deserialize_any(CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_bool(CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_i8(visitor)
    }
    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_i16(visitor)
    }
    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_i32(visitor)
    }
    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_i64(visitor)
    }
    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_u8(visitor)
    }
    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_u16(visitor)
    }
    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_u32(visitor)
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_u64(visitor)
    }
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_f32(visitor)
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_f64(visitor)
    }
    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_char(visitor)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_str += 1);
        self.inner.deserialize_str(visitor)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_string += 1);
        self.inner.deserialize_string(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_bytes(visitor)
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_byte_buf(visitor)
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_option(CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_unit(visitor)
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_unit_struct(name, visitor)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_newtype_struct(name, CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_seq(CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_tuple(len, CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_tuple_struct(name, len, CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_map += 1);
        self.inner.deserialize_map(CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_struct += 1);
        self.inner.deserialize_struct(name, fields, CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_enum(name, variants, CountingVisitor {
            inner: visitor,
            stats: self.stats,
        })
    }
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_identifier += 1);
        self.inner.deserialize_identifier(visitor)
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.bump(|s| s.deserialize_ignored_any += 1);
        self.inner.deserialize_ignored_any(visitor)
    }
}
