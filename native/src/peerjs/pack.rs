//! PeerJS BinaryPack (not MessagePack). The room protocol only needs JSON
//! values and the raw byte field of PeerJS's ordered chunk envelopes.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
const MTU: usize = 16300;
const MAX: usize = 1024 * 1024;
fn length(out: &mut Vec<u8>, n: usize, base: u8, extended: u8) -> Result<()> {
    ensure!(n <= MAX, "Пакет слишком большой");
    if n < 16 {
        out.push(base + n as u8)
    } else if n <= 65535 {
        out.push(extended);
        out.extend((n as u16).to_be_bytes());
    } else {
        out.push(extended + 1);
        out.extend((n as u32).to_be_bytes());
    }
    Ok(())
}
fn string(out: &mut Vec<u8>, s: &str) -> Result<()> {
    length(out, s.len(), 0xb0, 0xd8)?;
    out.extend(s.as_bytes());
    Ok(())
}
fn write(out: &mut Vec<u8>, value: &Value) -> Result<()> {
    match value {
        Value::Null => out.push(0xc0),
        Value::Bool(v) => out.push(if *v { 0xc3 } else { 0xc2 }),
        Value::Number(n) => {
            if let Some(v) = n.as_u64().and_then(|v| u32::try_from(v).ok()) {
                out.push(0xce);
                out.extend(v.to_be_bytes());
            } else {
                out.push(0xcb);
                out.extend(n.as_f64().context("Число")?.to_be_bytes());
            }
        }
        Value::String(s) => string(out, s)?,
        Value::Array(a) => {
            length(out, a.len(), 0x90, 0xdc)?;
            for v in a {
                write(out, v)?;
            }
        }
        Value::Object(o) => {
            length(out, o.len(), 0x80, 0xde)?;
            for (k, v) in o {
                string(out, k)?;
                write(out, v)?;
            }
        }
    }
    ensure!(out.len() <= MAX, "Пакет слишком большой");
    Ok(())
}
pub fn encode(v: &Value, id: u32) -> Result<Vec<Vec<u8>>> {
    let mut bytes = Vec::new();
    write(&mut bytes, v)?;
    if bytes.len() <= MTU {
        return Ok(vec![bytes]);
    }
    let total = bytes.len().div_ceil(MTU);
    bytes
        .chunks(MTU)
        .enumerate()
        .map(|(i, chunk)| {
            let mut b = vec![0x84];
            for (k, n) in [
                ("__peerData", id.max(1)),
                ("n", i as u32),
                ("total", total as u32),
            ] {
                string(&mut b, k)?;
                write(&mut b, &json!(n))?;
            }
            string(&mut b, "data")?;
            length(&mut b, chunk.len(), 0xa0, 0xda)?;
            b.extend(chunk);
            Ok(b)
        })
        .collect()
}
struct Reader<'a> {
    bytes: &'a [u8],
    raw: Option<&'a [u8]>,
    nodes: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (part, rest) = self.bytes.split_at_checked(n).context("Неполный пакет")?;
        self.bytes = rest;
        Ok(part)
    }
    fn number(&mut self, n: usize) -> Result<u64> {
        Ok(self.take(n)?.iter().fold(0, |acc, &v| acc << 8 | v as u64))
    }
    fn value(&mut self, depth: usize) -> Result<Value> {
        self.nodes += 1;
        ensure!(depth < 24 && self.nodes < 65536, "Сложный пакет");
        let tag = self.number(1)? as u8;
        let n = match tag {
            0x80..=0xbf => (tag & 15) as usize,
            0xd8..=0xdf => self.number(if tag & 1 == 0 { 2 } else { 4 })? as usize,
            _ => 0,
        };
        Ok(match tag {
            0..=127 => json!(tag),
            0xe0..=255 => json!(tag as i8),
            0xc0 | 0xc1 => Value::Null,
            0xc2 | 0xc3 => Value::Bool(tag == 0xc3),
            0xca => json!(f32::from_bits(self.number(4)? as u32)),
            0xcb => json!(f64::from_bits(self.number(8)?)),
            0xcc..=0xcf => json!(self.number(1 << (tag - 0xcc))?),
            0xd0..=0xd3 => {
                let width = 1 << (tag - 0xd0);
                let shift = 64 - width * 8;
                json!(((self.number(width)? << shift) as i64) >> shift)
            }
            0xb0..=0xbf | 0xd8 | 0xd9 => {
                Value::String(std::str::from_utf8(self.take(n)?)?.to_owned())
            }
            0xa0..=0xaf | 0xda | 0xdb => {
                ensure!(self.raw.is_none(), "Повтор данных");
                self.raw = Some(self.take(n)?);
                Value::Null
            }
            0x90..=0x9f | 0xdc | 0xdd => {
                let mut items = Vec::new();
                for _ in 0..n {
                    items.push(self.value(depth + 1)?);
                }
                Value::Array(items)
            }
            0x80..=0x8f | 0xde | 0xdf => {
                let mut map = serde_json::Map::new();
                for _ in 0..n {
                    let Value::String(k) = self.value(depth + 1)? else {
                        bail!("Поле пакета")
                    };
                    map.insert(k, self.value(depth + 1)?);
                }
                Value::Object(map)
            }
            _ => bail!("Неверный пакет PeerJS"),
        })
    }
}
#[derive(Default)]
pub struct Decoder {
    chunk: Option<(u64, usize, usize, Vec<u8>)>,
}
impl Decoder {
    pub fn packet(&mut self, buf: &[u8]) -> Result<Option<Value>> {
        ensure!(buf.len() <= MAX, "Пакет слишком большой");
        let mut r = Reader {
            bytes: buf,
            raw: None,
            nodes: 0,
        };
        let v = r.value(0)?;
        ensure!(r.bytes.is_empty() && v.is_object(), "Неверный пакет");
        let Some(raw) = r.raw else { return Ok(Some(v)) };
        let id = v["__peerData"].as_u64().context("Номер сообщения")?;
        let i = v["n"].as_u64().context("Номер части")? as usize;
        let total = v["total"].as_u64().context("Количество частей")? as usize;
        ensure!(
            total <= MAX.div_ceil(MTU) && i < total && raw.len() <= MTU,
            "Размер сообщения"
        );
        if i == 0 {
            self.chunk = Some((id, 0, total, Vec::new()));
        }
        let (key, next, count, data) = self.chunk.as_mut().context("Нет начала сообщения")?;
        ensure!(
            *key == id && *next == i && *count == total && data.len() + raw.len() <= MAX,
            "Порядок частей"
        );
        data.extend(raw);
        *next += 1;
        if *next < total {
            return Ok(None);
        }
        let full = self.chunk.take().unwrap().3;
        let mut r = Reader {
            bytes: &full,
            raw: None,
            nodes: 0,
        };
        let result = r.value(0)?;
        ensure!(
            r.bytes.is_empty() && r.raw.is_none() && result.is_object(),
            "Неверное сообщение"
        );
        Ok(Some(result))
    }
}
#[test]
fn ordered_chunks_and_unicode() {
    let mut d = Decoder::default();
    for body in ["Репетиция 🎸".to_owned(), "x".repeat(81000)] {
        let v = json!({"type":"roster","a":[null,true,false,42],"body":body});
        let chunks = encode(&v, 8).unwrap();
        for (i, c) in chunks.iter().enumerate() {
            assert_eq!(
                d.packet(c).unwrap().as_ref(),
                (i + 1 == chunks.len()).then_some(&v)
            );
        }
    }
    for bad in [
        &[0xdf, 255, 255, 255, 255][..],
        &[0x91; 64],
        &[0x81, 0xd9, 0, 0],
    ] {
        assert!(d.packet(bad).is_err());
    }
}
