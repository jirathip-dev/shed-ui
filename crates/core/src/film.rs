const START: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A picture and how long it stands, in milliseconds.
pub type Shot = (Vec<u8>, u16);

struct Parts<'a> {
    size: &'a [u8],
    head: Vec<(&'a [u8], &'a [u8])>,
    data: Vec<u8>,
}

fn sum(parts: &[&[u8]]) -> u32 {
    let mut all = u32::MAX;
    for byte in parts.iter().copied().flatten() {
        all ^= u32::from(*byte);
        for _ in 0..8 {
            all = if all & 1 == 1 { all >> 1 ^ 0xEDB8_8320 } else { all >> 1 };
        }
    }
    !all
}

fn put(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) -> Option<()> {
    out.extend(u32::try_from(data.len()).ok()?.to_be_bytes());
    out.extend(kind);
    out.extend(data);
    out.extend(sum(&[kind, data]).to_be_bytes());
    Some(())
}

fn parts(png: &[u8]) -> Option<Parts<'_>> {
    let mut rest = png.strip_prefix(START)?;
    let (mut size, mut head, mut data) = (None, Vec::new(), Vec::new());
    while let Some((long, after)) = rest.split_first_chunk::<4>() {
        let long = usize::try_from(u32::from_be_bytes(*long)).ok()?;
        let (kind, after) = after.split_at_checked(4)?;
        let (own, after) = after.split_at_checked(long)?;
        match kind {
            b"IHDR" => size = Some(own),
            b"IDAT" => data.extend(own),
            b"IEND" => break,
            _ if data.is_empty() => head.push((kind, own)),
            _ => {}
        }
        rest = after.get(4..)?;
    }
    let size = size.filter(|_| !data.is_empty())?;
    Some(Parts { size, head, data })
}

/// Put pictures of one size behind each other in a moving PNG. Those of another size are left out.
#[must_use]
pub fn film(shots: &[Shot]) -> Option<Vec<u8>> {
    let all = shots.iter().filter_map(|(png, stands)| Some((parts(png)?, *stands)));
    let mut all: Vec<(Parts<'_>, u16)> = all.collect();
    let size = all.first()?.0.size;
    all.retain(|(p, _)| p.size == size);
    let mut out = START.to_vec();
    put(&mut out, b"IHDR", size)?;
    let count = u32::try_from(all.len()).ok()?;
    put(&mut out, b"acTL", &[count.to_be_bytes(), 0_u32.to_be_bytes()].concat())?;
    for (kind, data) in &all.first()?.0.head {
        put(&mut out, kind, data)?;
    }
    let mut at = 0_u32;
    for (n, (shot, stands)) in all.iter().enumerate() {
        let [delay, unit] = [*stands, 1000].map(u16::to_be_bytes);
        let place = [0; 8];
        let how = [
            at.to_be_bytes().as_slice(),
            size.get(..8)?,
            &place,
            &delay,
            &unit,
            &[0, 0],
        ]
        .concat();
        put(&mut out, b"fcTL", &how)?;
        at += 1;
        if n == 0 {
            put(&mut out, b"IDAT", &shot.data)?;
        } else {
            let data: Vec<u8> = at.to_be_bytes().into_iter().chain(shot.data.iter().copied()).collect();
            put(&mut out, b"fdAT", &data)?;
            at += 1;
        }
    }
    put(&mut out, b"IEND", &[])?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, dot: u8) -> Vec<u8> {
        let mut out = START.to_vec();
        let size = [&width.to_be_bytes()[..], &1_u32.to_be_bytes(), &[8, 0, 0, 0, 0]].concat();
        put(&mut out, b"IHDR", &size).unwrap();
        put(&mut out, b"IDAT", &[dot]).unwrap();
        put(&mut out, b"IEND", &[]).unwrap();
        out
    }

    #[test]
    fn a_sum_is_the_one_png_uses() {
        assert_eq!(sum(&[b"IEND"]), 0xAE42_6082);
    }

    #[test]
    fn pictures_of_one_size_follow_each_other() {
        let made = film(&[(png(1, 7), 250), (png(2, 8), 250), (png(1, 9), 500)]).unwrap();
        let kinds: Vec<&[u8]> = made.windows(4).filter(|w| *w == b"fcTL" || *w == b"fdAT").collect();
        assert_eq!(kinds, [b"fcTL", b"fcTL", b"fdAT"]);
        let first = parts(&made).unwrap();
        assert_eq!((first.data, first.head.len()), (vec![7], 2));
        assert!(made.windows(5).any(|w| w == [0, 0, 0, 2, 9]));
        assert!(made.windows(4).any(|w| w == [1, 0xF4, 3, 0xE8]));
        assert_eq!(film(&[]), None);
        assert_eq!(film(&[(b"no".to_vec(), 1)]), None);
    }
}
