// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! TrueType programs (ISO 32000-1, 9.6.3 and 9.9): glyph count, widths, which glyphs have an
//! outline, and the tables that find a glyph for a character code or a name.

use super::{names::MAC_GLYPHS, u16_at, u32_at, u8_at, MAX_ENTRIES};
use crate::fasthash::FastMap;

/// Tables in one font program. Real ones have about 20.
const MAX_TABLES: usize = 512;
/// Subtables read from one `cmap`. Real ones have fewer than 10.
const MAX_CMAPS: usize = 32;

/// The bytes of a table in an sfnt container.
pub fn table<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let count = usize::from(u16_at(data, 4)?).min(MAX_TABLES);
    let entry = (0..count)
        .map(|i| 12 + 16 * i)
        .find(|&at| data.get(at..at + 4) == Some(tag))?;
    let offset = u32_at(data, entry + 8)? as usize;
    let length = u32_at(data, entry + 12)? as usize;
    let rest = data.get(offset..)?;
    Some(&rest[..length.min(rest.len())])
}

pub struct TrueType<'a> {
    glyphs: u32,
    units: f64,
    hmtx: &'a [u8],
    /// Glyphs with a width of their own; the ones after them are as wide as the last.
    widths: u32,
    loca: &'a [u8],
    long_loca: bool,
    pub cmaps: Vec<Cmap<'a>>,
    post: &'a [u8],
}

impl<'a> TrueType<'a> {
    pub fn parse(data: &'a [u8]) -> Option<Self> {
        let glyphs = u32::from(u16_at(table(data, b"maxp")?, 4)?);
        let head = table(data, b"head")?;
        let units = f64::from(u16_at(head, 18)?);
        if glyphs == 0 || units == 0. {
            return None;
        }
        let or_empty = |tag| table(data, tag).unwrap_or_default();
        Some(Self {
            glyphs,
            units,
            hmtx: or_empty(b"hmtx"),
            widths: u32::from(u16_at(or_empty(b"hhea"), 34).unwrap_or(0)),
            loca: or_empty(b"loca"),
            long_loca: u16_at(head, 50)? != 0,
            cmaps: read_cmaps(or_empty(b"cmap")),
            post: or_empty(b"post"),
        })
    }

    pub fn glyph_count(&self) -> u32 {
        self.glyphs
    }

    pub fn width(&self, glyph: u32) -> Option<f64> {
        let own = glyph.min(self.widths.checked_sub(1)?);
        let width = u16_at(self.hmtx, own as usize * 4)?;
        Some(f64::from(width) * 1000. / self.units)
    }

    /// Whether the glyph draws something. A space does not, and neither does a glyph that was
    /// taken out of a subset.
    pub fn has_outline(&self, glyph: u32) -> bool {
        let offset = |i: usize| {
            if self.long_loca {
                u32_at(self.loca, i * 4)
            } else {
                u16_at(self.loca, i * 2).map(u32::from)
            }
        };
        let glyph = glyph as usize;
        matches!((offset(glyph), offset(glyph + 1)), (Some(a), Some(b)) if a < b)
    }

    pub fn cmap(&self, platform: u16, encoding: u16) -> Option<&Cmap<'a>> {
        self.cmaps
            .iter()
            .find(|c| (c.platform, c.encoding) == (platform, encoding))
    }

    /// Glyphs by their name in the `post` table.
    pub fn glyph_names(&self) -> FastMap<&'a [u8], u32> {
        let mut found = FastMap::default();
        for (name, glyph) in self.names().into_iter().zip(0..) {
            if let Some(name) = name {
                found.entry(name).or_insert(glyph);
            }
        }
        found
    }

    /// The names that the `post` table has for the glyphs, from glyph 0 on.
    pub fn names(&self) -> Vec<Option<&'a [u8]>> {
        match u32_at(self.post, 0) {
            Some(0x0001_0000) => {
                let names = MAC_GLYPHS.iter().zip(0..self.glyphs);
                names.map(|(name, _)| Some(name.as_bytes())).collect()
            }
            Some(0x0002_0000) => {
                let count = u16_at(self.post, 32).map_or(0, usize::from);
                let mut strings = Vec::new();
                let mut at = 34 + 2 * count;
                while let Some(length) =
                    u8_at(self.post, at).filter(|_| strings.len() < MAX_ENTRIES)
                {
                    let end = at + 1 + usize::from(length);
                    let Some(name) = self.post.get(at + 1..end) else {
                        break;
                    };
                    strings.push(name);
                    at = end;
                }
                let index = |glyph| u16_at(self.post, 34 + 2 * glyph).map(usize::from);
                let names = (0..count).map_while(index).map(|index| {
                    match index.checked_sub(MAC_GLYPHS.len()) {
                        None => Some(MAC_GLYPHS[index].as_bytes()),
                        Some(own) => strings.get(own).copied(),
                    }
                });
                names.collect()
            }
            _ => Vec::new(),
        }
    }
}

/// One subtable of the `cmap` table.
pub struct Cmap<'a> {
    pub platform: u16,
    pub encoding: u16,
    /// `None`: a format that is not read here.
    map: Option<Map<'a>>,
}

enum Map<'a> {
    Bytes(&'a [u8]),
    /// First code and one 16-bit glyph for each code.
    Trimmed(u32, &'a [u8]),
    /// Sorted by the last code.
    Segments(Vec<Segment>, &'a [u8]),
    /// `(last code, first code, first glyph)`, sorted.
    Groups(Vec<(u32, u32, u32)>),
}

struct Segment {
    last: u16,
    first: u16,
    delta: u16,
    /// Where the glyphs of this segment start in the subtable; 0 if `delta` alone gives them.
    glyphs: usize,
}

impl Cmap<'_> {
    /// Whether the codes are those of Unicode.
    pub fn is_unicode(&self) -> bool {
        matches!((self.platform, self.encoding), (0, _) | (3, 1 | 10))
    }

    /// Calls `found` with codes and their glyphs, for at most `limit` codes. Returns how many were read.
    pub fn each(&self, limit: usize, mut found: impl FnMut(u32, u32)) -> usize {
        let mut left = limit;
        let mut range = |first: u32, last: u32, glyph: &dyn Fn(u32) -> Option<u32>| {
            for code in (first..=last).take(left) {
                left -= 1;
                if let Some(glyph) = glyph(code).filter(|&g| g != 0) {
                    found(code, glyph);
                }
            }
        };
        match &self.map {
            None => {}
            Some(Map::Bytes(_)) => range(0, 255, &|code| self.glyph(code)),
            Some(Map::Trimmed(first, glyphs)) => {
                let count = (glyphs.len() / 2) as u32;
                range(*first, first.saturating_add(count), &|code| {
                    self.glyph(code)
                });
            }
            Some(Map::Segments(segments, data)) => {
                for s in segments {
                    range(s.first.into(), s.last.into(), &|code| {
                        segment_glyph(std::slice::from_ref(s), data, code as u16)
                    });
                }
            }
            Some(Map::Groups(groups)) => {
                for &(last, first, glyph) in groups {
                    range(first, last, &|code| Some(glyph.wrapping_add(code - first)));
                }
            }
        }
        limit - left
    }

    /// The glyph for a code, 0 if there is none. `None` if the subtable cannot be read.
    pub fn glyph(&self, code: u32) -> Option<u32> {
        let glyph = match self.map.as_ref()? {
            Map::Bytes(glyphs) => glyphs.get(code as usize).map(|&g| u32::from(g)),
            Map::Trimmed(first, glyphs) => code
                .checked_sub(*first)
                .and_then(|i| u16_at(glyphs, i as usize * 2))
                .map(u32::from),
            Map::Segments(segments, data) => u16::try_from(code)
                .ok()
                .and_then(|code| segment_glyph(segments, data, code)),
            Map::Groups(groups) => groups
                .get(groups.partition_point(|g| g.0 < code))
                .filter(|g| g.1 <= code)
                .map(|g| g.2.wrapping_add(code - g.1)),
        };
        Some(glyph.unwrap_or(0))
    }
}

fn segment_glyph(segments: &[Segment], data: &[u8], code: u16) -> Option<u32> {
    let segment = segments
        .get(segments.partition_point(|s| s.last < code))
        .filter(|s| s.first <= code)?;
    let glyph = if segment.glyphs == 0 {
        code
    } else {
        match u16_at(data, segment.glyphs + 2 * usize::from(code - segment.first))? {
            0 => return None,
            glyph => glyph,
        }
    };
    Some(u32::from(glyph.wrapping_add(segment.delta)))
}

fn read_cmaps(cmap: &[u8]) -> Vec<Cmap<'_>> {
    let count = u16_at(cmap, 2).map_or(0, usize::from).min(MAX_CMAPS);
    (0..count)
        .map_while(|i| {
            let entry = 4 + 8 * i;
            let offset = u32_at(cmap, entry + 4)? as usize;
            Some(Cmap {
                platform: u16_at(cmap, entry)?,
                encoding: u16_at(cmap, entry + 2)?,
                map: cmap.get(offset..).and_then(read_map),
            })
        })
        .collect()
}

fn read_map(data: &[u8]) -> Option<Map<'_>> {
    match u16_at(data, 0)? {
        0 => Some(Map::Bytes(data.get(6..).map(|d| &d[..d.len().min(256)])?)),
        4 => {
            let count = usize::from(u16_at(data, 6)? / 2);
            let column = |n: usize, i: usize| 14 + 2 * (n * count + i) + if n > 0 { 2 } else { 0 };
            let mut segments: Vec<Segment> = (0..count)
                .map_while(|i| {
                    let offset = usize::from(u16_at(data, column(3, i))?);
                    Some(Segment {
                        last: u16_at(data, column(0, i))?,
                        first: u16_at(data, column(1, i))?,
                        delta: u16_at(data, column(2, i))?,
                        // 0xFFFF is a common error in the last segment and means no glyph.
                        glyphs: match offset {
                            0 => 0,
                            0xFFFF => usize::MAX / 2,
                            _ => column(3, i) + offset,
                        },
                    })
                })
                .collect();
            segments.sort_by_key(|s| s.last);
            Some(Map::Segments(segments, data))
        }
        6 => {
            let count = usize::from(u16_at(data, 8)?);
            let glyphs = data.get(10..)?;
            let glyphs = &glyphs[..glyphs.len().min(2 * count)];
            Some(Map::Trimmed(u32::from(u16_at(data, 6)?), glyphs))
        }
        12 => {
            let count = u32_at(data, 12)? as usize;
            let mut groups: Vec<(u32, u32, u32)> = (data.get(16..)?.as_chunks::<12>().0.iter())
                .take(count.min(MAX_ENTRIES))
                .filter_map(|g| Some((u32_at(g, 4)?, u32_at(g, 0)?, u32_at(g, 8)?)))
                .collect();
            groups.sort_unstable();
            Some(Map::Groups(groups))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(cmap: &Cmap, limit: usize) -> (Vec<(u32, u32)>, usize) {
        let mut found = Vec::new();
        let read = cmap.each(limit, |code, glyph| found.push((code, glyph)));
        (found, read)
    }

    fn cmap(map: Map) -> Cmap {
        Cmap {
            platform: 3,
            encoding: 1,
            map: Some(map),
        }
    }

    /// Each code that `each` names leads to the same glyph with `glyph`.
    #[test]
    fn walks_through_each_kind_of_map() {
        let segment = |first, last, delta| Segment {
            last,
            first,
            delta,
            glyphs: 0,
        };
        let maps = [
            (Map::Bytes(&[0, 5, 0, 7]), vec![(1, 5), (3, 7)]),
            (
                Map::Trimmed(65, &[0, 2, 0, 0, 0, 4]),
                vec![(65, 2), (67, 4)],
            ),
            (
                Map::Segments(vec![segment(32, 33, 1), segment(97, 97, 0xFFFF)], &[]),
                vec![(32, 33), (33, 34), (97, 96)],
            ),
            (
                Map::Groups(vec![(0x2B8A, 0x2B89, 3), (0x1F600, 0x1F600, 9)]),
                vec![(0x2B89, 3), (0x2B8A, 4), (0x1F600, 9)],
            ),
        ];
        for (map, expected) in maps {
            let cmap = cmap(map);
            let (found, _) = codes(&cmap, 1000);
            assert_eq!(found, expected);
            assert!(found.iter().all(|&(c, g)| cmap.glyph(c) == Some(g)));
        }
    }

    /// A few bytes can stand for any number of codes.
    #[test]
    fn stops_at_the_limit() {
        let cmap = cmap(Map::Groups(vec![(u32::MAX, 0, 1); 1000]));
        let (found, read) = codes(&cmap, 100);
        assert_eq!((found.len(), read), (100, 100));
        assert_eq!(codes(&cmap, 0), (Vec::new(), 0));
    }
}
