const SPS: u8 = 7;
const LONGEST_CYCLE: u32 = 255;
const MOST_BUFFERS: u32 = 32;

pub fn config(avcc: &[u8]) -> Vec<u8> {
    rewrite_config(avcc).unwrap_or_else(|| avcc.to_vec())
}

pub fn frame(data: Vec<u8>) -> Vec<u8> {
    if units(&data).any(|unit| kind(unit) == Some(SPS)) {
        rewrite_frame(&data).unwrap_or(data)
    } else {
        data
    }
}

fn kind(unit: &[u8]) -> Option<u8> {
    unit.first().map(|first| first & 0x1F)
}

fn units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let (length, tail) = rest.split_first_chunk::<4>()?;
        let unit = tail.get(..u32::from_be_bytes(*length) as usize)?;
        rest = &tail[unit.len()..];
        Some(unit)
    })
}

fn rewrite_frame(data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(data.len() + 16);
    let mut read = 0;
    for unit in units(data) {
        read += unit.len() + 4;
        let changed = (kind(unit) == Some(SPS)).then(|| sps(unit)).flatten();
        let unit = changed.as_deref().unwrap_or(unit);
        out.extend_from_slice(&(unit.len() as u32).to_be_bytes());
        out.extend_from_slice(unit);
    }
    (read == data.len()).then_some(out)
}

fn rewrite_config(avcc: &[u8]) -> Option<Vec<u8>> {
    let mut out = avcc.get(..6)?.to_vec();
    let mut at = 6;
    for _ in 0..avcc[5] & 0x1F {
        let length = usize::from(u16::from_be_bytes([*avcc.get(at)?, *avcc.get(at + 1)?]));
        let unit = avcc.get(at + 2..at + 2 + length)?;
        at += 2 + length;
        let changed = sps(unit)?;
        out.extend_from_slice(&u16::try_from(changed.len()).ok()?.to_be_bytes());
        out.extend_from_slice(&changed);
    }
    out.extend_from_slice(avcc.get(at..)?);
    Some(out)
}

struct Bits {
    data: Vec<u8>,
    at: usize,
    out: Vec<u8>,
    written: usize,
}

impl Bits {
    fn peek(&mut self) -> Option<bool> {
        let byte = *self.data.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1 == 1;
        self.at += 1;
        Some(bit)
    }

    fn put(&mut self, bit: bool) {
        if self.written.is_multiple_of(8) {
            self.out.push(0);
        }
        if bit {
            if let Some(last) = self.out.last_mut() {
                *last |= 1 << (7 - self.written % 8);
            }
        }
        self.written += 1;
    }

    fn flag(&mut self) -> Option<bool> {
        let bit = self.peek()?;
        self.put(bit);
        Some(bit)
    }

    fn copy(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            value = value << 1 | u32::from(self.flag()?);
        }
        Some(value)
    }

    fn golomb(&mut self, keep: bool) -> Option<u32> {
        let mut zeros = 0;
        while !self.peek()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let mut value = 1u64;
        for _ in 0..zeros {
            value = value << 1 | u64::from(self.peek()?);
        }
        let value = u32::try_from(value - 1).ok()?;
        if keep {
            self.put_golomb(value);
        }
        Some(value)
    }

    fn number(&mut self) -> Option<u32> {
        self.golomb(true)
    }

    fn put_golomb(&mut self, value: u32) {
        let value = u64::from(value) + 1;
        let length = 64 - value.leading_zeros();
        for _ in 1..length {
            self.put(false);
        }
        for bit in (0..length).rev() {
            self.put(value >> bit & 1 == 1);
        }
    }

    fn signed(&mut self) -> Option<i64> {
        let value = i64::from(self.number()?);
        Some(if value % 2 == 1 {
            (value + 1) / 2
        } else {
            -(value / 2)
        })
    }

    fn finish(mut self) -> Vec<u8> {
        self.put(true);
        self.out
    }
}

fn sps(unit: &[u8]) -> Option<Vec<u8>> {
    let (first, body) = unit.split_first()?;
    let mut bits = Bits {
        data: plain(body),
        at: 0,
        out: Vec::with_capacity(unit.len() + 16),
        written: 0,
    };
    let references = picture(&mut bits)?;
    let described = bits.peek()?;
    bits.put(true);
    let restricted = if described {
        usability(&mut bits)?
    } else {
        for _ in 0..8 {
            bits.put(false);
        }
        false
    };
    bits.put(true);
    if restricted {
        bits.flag()?;
        for _ in 0..4 {
            bits.number()?;
        }
        bits.golomb(false)?;
        bits.golomb(false)?;
        bits.put_golomb(0);
        bits.put_golomb(references.max(1));
    } else {
        bits.put(true);
        for value in [2, 1, 16, 16, 0, references.max(1)] {
            bits.put_golomb(value);
        }
    }
    let mut out = vec![*first];
    out.extend(guarded(&bits.finish()));
    Some(out)
}

fn picture(bits: &mut Bits) -> Option<u32> {
    let profile = bits.copy(8)?;
    bits.copy(16)?;
    bits.number()?;
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        let chroma = bits.number()?;
        if chroma == 3 {
            bits.flag()?;
        }
        bits.number()?;
        bits.number()?;
        bits.flag()?;
        if bits.flag()? {
            for at in 0..if chroma == 3 { 12 } else { 8 } {
                if bits.flag()? {
                    scaling(bits, if at < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    bits.number()?;
    match bits.number()? {
        0 => {
            bits.number()?;
        }
        1 => {
            bits.flag()?;
            bits.signed()?;
            bits.signed()?;
            let cycle = bits.number()?;
            if cycle > LONGEST_CYCLE {
                return None;
            }
            for _ in 0..cycle {
                bits.signed()?;
            }
        }
        _ => {}
    }
    let references = bits.number()?;
    if references > MOST_BUFFERS {
        return None;
    }
    bits.flag()?;
    bits.number()?;
    bits.number()?;
    if !bits.flag()? {
        bits.flag()?;
    }
    bits.flag()?;
    if bits.flag()? {
        for _ in 0..4 {
            bits.number()?;
        }
    }
    Some(references)
}

fn scaling(bits: &mut Bits, size: u32) -> Option<()> {
    let (mut last, mut next) = (8i64, 8i64);
    for _ in 0..size {
        if next != 0 {
            next = (last + bits.signed()? + 256).rem_euclid(256);
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

fn usability(bits: &mut Bits) -> Option<bool> {
    if bits.flag()? && bits.copy(8)? == 255 {
        bits.copy(32)?;
    }
    if bits.flag()? {
        bits.flag()?;
    }
    if bits.flag()? {
        bits.copy(4)?;
        if bits.flag()? {
            bits.copy(24)?;
        }
    }
    if bits.flag()? {
        bits.number()?;
        bits.number()?;
    }
    if bits.flag()? {
        bits.copy(32)?;
        bits.copy(32)?;
        bits.flag()?;
    }
    let network = bits.flag()?;
    if network {
        buffering(bits)?;
    }
    let coded = bits.flag()?;
    if coded {
        buffering(bits)?;
    }
    if network || coded {
        bits.flag()?;
    }
    bits.flag()?;
    bits.peek()
}

fn buffering(bits: &mut Bits) -> Option<()> {
    let count = bits.number()?;
    if count > MOST_BUFFERS {
        return None;
    }
    bits.copy(8)?;
    for _ in 0..=count {
        bits.number()?;
        bits.number()?;
        bits.flag()?;
    }
    bits.copy(20)?;
    Some(())
}

fn plain(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let mut zeros = 0;
    for &byte in body {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

fn guarded(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 4);
    let mut zeros = 0;
    for &byte in body {
        if zeros >= 2 && byte <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        out.push(byte);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const APPLE: &str = "01640028ffe1000c27640028ac5680780227e54001000428ee3cb0fdf8f800";
    const X264: &str =
        "0142c02affe100186742c02ada01e0089f970110000003001000000788f1832a01000468ce05f2";

    fn bytes(hex: &str) -> Vec<u8> {
        hex::decode(hex).unwrap()
    }

    fn first_sps(avcc: &[u8]) -> &[u8] {
        let length = usize::from(u16::from_be_bytes([avcc[6], avcc[7]]));
        &avcc[8..8 + length]
    }

    fn restriction(unit: &[u8]) -> Option<(u32, u32)> {
        let mut bits = Bits {
            data: plain(&unit[1..]),
            at: 0,
            out: Vec::new(),
            written: 0,
        };
        picture(&mut bits)?;
        if !bits.flag()? || !usability(&mut bits)? {
            return None;
        }
        bits.flag()?;
        for _ in 0..4 {
            bits.number()?;
        }
        Some((bits.number()?, bits.number()?))
    }

    #[test]
    fn a_stream_that_says_nothing_learns_to_show_frames_at_once() {
        let before = bytes(APPLE);
        assert_eq!(restriction(first_sps(&before)), None);
        let after = config(&before);
        assert_eq!(restriction(first_sps(&after)), Some((0, 1)));
        assert_eq!(after[..6], before[..6]);
        let (old, new) = (8 + first_sps(&before).len(), 8 + first_sps(&after).len());
        assert_eq!(after[new..], before[old..]);
        assert_eq!(config(&after), after);
    }

    #[test]
    fn a_stream_that_is_already_right_does_not_change() {
        let config_before = bytes(X264);
        assert_eq!(restriction(first_sps(&config_before)), Some((0, 1)));
        assert_eq!(config(&config_before), config_before);
    }

    #[test]
    fn the_same_header_inside_a_frame_is_fixed_too() {
        let avcc = bytes(APPLE);
        let unit = first_sps(&avcc);
        let picture = [0x65, 1, 2, 3];
        let pack = |parts: &[&[u8]]| {
            parts
                .iter()
                .flat_map(|part| [&(part.len() as u32).to_be_bytes()[..], part].concat())
                .collect::<Vec<u8>>()
        };
        let fixed = frame(pack(&[unit, &picture]));
        let parts: Vec<&[u8]> = units(&fixed).collect();
        assert_eq!(restriction(parts[0]), Some((0, 1)));
        assert_eq!(parts[1], picture);
        let plain = pack(&[&picture, &picture]);
        assert_eq!(frame(plain.clone()), plain);
    }

    #[test]
    fn broken_headers_pass_through_untouched() {
        for whole in [bytes(APPLE), bytes(X264)] {
            for cut in 0..8 + first_sps(&whole).len() {
                assert_eq!(config(&whole[..cut]), whole[..cut], "cut at {cut}");
            }
        }
        let mut cut = vec![0, 0, 0, 200, 0x67, 1, 2];
        assert_eq!(frame(cut.clone()), cut);
        cut.extend([0; 3]);
        assert_eq!(frame(cut.clone()), cut);
    }

    #[test]
    fn numbers_survive_the_round_trip() {
        for value in [0, 1, 2, 7, 8, 255, 65_535, u32::MAX - 1] {
            let mut bits = Bits {
                data: Vec::new(),
                at: 0,
                out: Vec::new(),
                written: 0,
            };
            bits.put_golomb(value);
            bits.data = std::mem::take(&mut bits.out);
            bits.written = 0;
            assert_eq!(bits.number(), Some(value));
        }
        assert_eq!(guarded(&[0, 0, 1, 0, 0, 0]), [0, 0, 3, 1, 0, 0, 3, 0]);
        assert_eq!(plain(&guarded(&[0, 0, 0, 0, 3])), [0, 0, 0, 0, 3]);
    }
}
