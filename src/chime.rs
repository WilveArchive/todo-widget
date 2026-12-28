//! The time-up sound: a Windows wav made a little louder and played twice, built in memory.
//! Pure: bytes in, bytes out (the file is read and played in `win.rs`).

/// `wav` (16-bit PCM) with every sample times `gain` (clipped), played `times` times with
/// `gap_ms` of silence between. None when it is not a 16-bit PCM wav.
pub fn louder_repeated(wav: &[u8], gain: f32, times: usize, gap_ms: u32) -> Option<Vec<u8>> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" { return None; }
    let u16_at = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32_at = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    // walk the chunks: fmt (PCM, 16-bit) and data
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= wav.len() && (fmt.is_none() || data.is_none()) {
        let len = u32_at(wav, i + 4) as usize;
        let body = wav.get(i + 8..(i + 8).checked_add(len)?)?;
        match &wav[i..i + 4] {
            b"fmt " if len >= 16 => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + len + (len & 1); // chunks are padded to even sizes
    }
    let (fmt, data) = (fmt?, data?);
    let (format, ch, rate, bits) = (u16_at(fmt, 0), u16_at(fmt, 2), u32_at(fmt, 4), u16_at(fmt, 14));
    // sane values only: a bogus header must not ask for a huge buffer or overflow the sizes below
    if format != 1 || bits != 16 || !(1..=8).contains(&ch) || !(1000..=192_000).contains(&rate) { return None; }

    let loud: Vec<u8> = data.chunks_exact(2)
        .flat_map(|s| {
            let v = (f32::from(i16::from_le_bytes([s[0], s[1]])) * gain).round();
            (v.clamp(-32768.0, 32767.0) as i16).to_le_bytes()
        })
        .collect();
    let gap = vec![0u8; (u64::from(rate) * u64::from(gap_ms) / 1000) as usize * usize::from(ch) * 2];
    let mut pcm: Vec<u8> = Vec::with_capacity((loud.len() + gap.len()) * times);
    for k in 0..times {
        if k > 0 { pcm.extend(&gap); }
        pcm.extend(&loud);
    }

    let mut out: Vec<u8> = Vec::with_capacity(44 + pcm.len());
    out.extend(b"RIFF");
    out.extend((36 + pcm.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(ch.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(ch) * 2).to_le_bytes());
    out.extend((ch * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((pcm.len() as u32).to_le_bytes());
    out.extend(pcm);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16-bit PCM wav: `ch` channels at `rate` Hz with these samples.
    fn wav(ch: u16, rate: u32, samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut v = Vec::new();
        v.extend(b"RIFF"); v.extend((36 + data.len() as u32).to_le_bytes()); v.extend(b"WAVE");
        v.extend(b"fmt "); v.extend(16u32.to_le_bytes()); v.extend(1u16.to_le_bytes());
        v.extend(ch.to_le_bytes()); v.extend(rate.to_le_bytes());
        v.extend((rate * ch as u32 * 2).to_le_bytes()); v.extend((ch * 2).to_le_bytes()); v.extend(16u16.to_le_bytes());
        v.extend(b"data"); v.extend((data.len() as u32).to_le_bytes()); v.extend(data);
        v
    }

    #[test]
    fn samples_are_louder_repeated_with_silence_between() {
        let out = louder_repeated(&wav(1, 1000, &[100, -200, 30000]), 1.5, 2, 2).unwrap();
        // 2 ms at 1000 Hz mono = 2 silent samples between the two copies; 30000*1.5 clips
        assert_eq!(out, wav(1, 1000, &[150, -300, 32767, 0, 0, 150, -300, 32767]));
    }

    #[test]
    fn stereo_gap_keeps_whole_frames() {
        let out = louder_repeated(&wav(2, 1000, &[1, 2]), 1.0, 2, 1).unwrap();
        assert_eq!(out, wav(2, 1000, &[1, 2, 0, 0, 1, 2]));
    }

    #[test]
    fn extra_chunks_before_data_are_skipped() {
        let mut v = wav(1, 1000, &[10]);
        let list = [b"LIST".as_slice(), &4u32.to_le_bytes(), b"abcd"].concat();
        v.splice(36..36, list);
        assert_eq!(louder_repeated(&v, 2.0, 1, 0).unwrap(), wav(1, 1000, &[20]));
    }

    #[test]
    fn not_a_pcm16_wav_is_none() {
        assert_eq!(louder_repeated(b"nope", 1.0, 1, 0), None);
        let mut v = wav(1, 1000, &[10]);
        v[34] = 8; // 8-bit
        assert_eq!(louder_repeated(&v, 1.0, 1, 0), None);
    }

    #[test]
    fn absurd_rate_or_channels_are_refused() {
        let mut v = wav(1, 1000, &[10]);
        v[24..28].copy_from_slice(&u32::MAX.to_le_bytes()); // rate
        assert_eq!(louder_repeated(&v, 1.0, 2, 400), None);
        let mut v = wav(1, 8000, &[10]);
        v[22..24].copy_from_slice(&65535u16.to_le_bytes()); // channels
        assert_eq!(louder_repeated(&v, 1.0, 2, 400), None);
    }

    #[test]
    fn a_broken_chunk_after_the_data_is_ignored() {
        let mut v = wav(1, 8000, &[10]);
        v.extend(b"junk"); v.extend(999u32.to_le_bytes()); v.extend(b"xy");
        assert_eq!(louder_repeated(&v, 1.0, 1, 0).unwrap(), wav(1, 8000, &[10]));
    }
}
