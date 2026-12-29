use std::io::Read;

use flate2::read::ZlibDecoder;

/// QQ Music QRC 24-byte 3DES key (`!@#)(*$%123ZXC!@!@#)(NHL`).
const QRC_KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";

/// QQ Music's proprietary DES S-boxes (containing Tencent's two hardcoded typos
/// in S-box 2 and S-box 4).
const SBOX: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7,
        0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11, 9, 5, 3, 8,
        4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0,
        15, 12, 8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10,
        3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1, 10, 6, 9, 11, 5,
        0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15,
        13, 8, 10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8,
        13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12, 11, 15, 1,
        13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7,
        1, 10, 13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15,
        13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1, 10, 14, 9,
        10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4,
        3, 15, 0, 6, 10, 10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9,
        14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10, 3, 9, 8, 6,
        4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14,
        11, 8, 12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11,
        10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14, 0, 11, 3, 8,
        9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6,
        4, 3, 2, 12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1,
        13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12, 2, 15, 8, 6,
        1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2,
        6, 11, 13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7,
        1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11, 0, 14, 9, 2,
        7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8,
        2, 1, 14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

const KEY_RND_SHIFT: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const KEY_PERM_C: [usize; 28] = [
    56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17,
    9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35,
];
const KEY_PERM_D: [usize; 28] = [
    62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21,
    13, 5, 60, 52, 44, 36, 28, 20, 12, 4, 27, 19, 11, 3,
];
const KEY_COMPRESSION: [usize; 48] = [
    13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3,
    25, 7, 15, 6, 26, 19, 12, 1, 40, 51, 30, 36, 46, 54, 29, 39,
    50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
];

#[inline]
fn bitnum(a: &[u8], b: usize, c: u32) -> u32 {
    (((a[(b / 32) * 4 + 3 - (b % 32) / 8] >> (7 - (b % 8))) & 1) as u32) << c
}

#[inline]
fn bitnum_intr(a: u32, b: usize, c: u32) -> u32 {
    ((a >> (31 - b)) & 1) << c
}

#[inline]
fn bitnum_intl(a: u32, b: u32, c: u32) -> u32 {
    ((a << b) & 0x8000_0000) >> c
}

#[inline]
fn sbox_bit(a: u8) -> usize {
    ((a & 32) | ((a & 31) >> 1) | ((a & 1) << 4)) as usize
}

fn initial_permutation(d: &[u8; 8]) -> (u32, u32) {
    let s0 = bitnum(d, 57, 31) | bitnum(d, 49, 30) | bitnum(d, 41, 29) | bitnum(d, 33, 28)
        | bitnum(d, 25, 27) | bitnum(d, 17, 26) | bitnum(d, 9, 25) | bitnum(d, 1, 24)
        | bitnum(d, 59, 23) | bitnum(d, 51, 22) | bitnum(d, 43, 21) | bitnum(d, 35, 20)
        | bitnum(d, 27, 19) | bitnum(d, 19, 18) | bitnum(d, 11, 17) | bitnum(d, 3, 16)
        | bitnum(d, 61, 15) | bitnum(d, 53, 14) | bitnum(d, 45, 13) | bitnum(d, 37, 12)
        | bitnum(d, 29, 11) | bitnum(d, 21, 10) | bitnum(d, 13, 9) | bitnum(d, 5, 8)
        | bitnum(d, 63, 7) | bitnum(d, 55, 6) | bitnum(d, 47, 5) | bitnum(d, 39, 4)
        | bitnum(d, 31, 3) | bitnum(d, 23, 2) | bitnum(d, 15, 1) | bitnum(d, 7, 0);

    let s1 = bitnum(d, 56, 31) | bitnum(d, 48, 30) | bitnum(d, 40, 29) | bitnum(d, 32, 28)
        | bitnum(d, 24, 27) | bitnum(d, 16, 26) | bitnum(d, 8, 25) | bitnum(d, 0, 24)
        | bitnum(d, 58, 23) | bitnum(d, 50, 22) | bitnum(d, 42, 21) | bitnum(d, 34, 20)
        | bitnum(d, 26, 19) | bitnum(d, 18, 18) | bitnum(d, 10, 17) | bitnum(d, 2, 16)
        | bitnum(d, 60, 15) | bitnum(d, 52, 14) | bitnum(d, 44, 13) | bitnum(d, 36, 12)
        | bitnum(d, 28, 11) | bitnum(d, 20, 10) | bitnum(d, 12, 9) | bitnum(d, 4, 8)
        | bitnum(d, 62, 7) | bitnum(d, 54, 6) | bitnum(d, 46, 5) | bitnum(d, 38, 4)
        | bitnum(d, 30, 3) | bitnum(d, 22, 2) | bitnum(d, 14, 1) | bitnum(d, 6, 0);

    (s0, s1)
}

fn inverse_permutation(s0: u32, s1: u32) -> [u8; 8] {
    let mut data = [0u8; 8];
    data[3] = (bitnum_intr(s1, 7, 7) | bitnum_intr(s0, 7, 6) | bitnum_intr(s1, 15, 5)
        | bitnum_intr(s0, 15, 4) | bitnum_intr(s1, 23, 3) | bitnum_intr(s0, 23, 2)
        | bitnum_intr(s1, 31, 1) | bitnum_intr(s0, 31, 0)) as u8;
    data[2] = (bitnum_intr(s1, 6, 7) | bitnum_intr(s0, 6, 6) | bitnum_intr(s1, 14, 5)
        | bitnum_intr(s0, 14, 4) | bitnum_intr(s1, 22, 3) | bitnum_intr(s0, 22, 2)
        | bitnum_intr(s1, 30, 1) | bitnum_intr(s0, 30, 0)) as u8;
    data[1] = (bitnum_intr(s1, 5, 7) | bitnum_intr(s0, 5, 6) | bitnum_intr(s1, 13, 5)
        | bitnum_intr(s0, 13, 4) | bitnum_intr(s1, 21, 3) | bitnum_intr(s0, 21, 2)
        | bitnum_intr(s1, 29, 1) | bitnum_intr(s0, 29, 0)) as u8;
    data[0] = (bitnum_intr(s1, 4, 7) | bitnum_intr(s0, 4, 6) | bitnum_intr(s1, 12, 5)
        | bitnum_intr(s0, 12, 4) | bitnum_intr(s1, 20, 3) | bitnum_intr(s0, 20, 2)
        | bitnum_intr(s1, 28, 1) | bitnum_intr(s0, 28, 0)) as u8;
    data[7] = (bitnum_intr(s1, 3, 7) | bitnum_intr(s0, 3, 6) | bitnum_intr(s1, 11, 5)
        | bitnum_intr(s0, 11, 4) | bitnum_intr(s1, 19, 3) | bitnum_intr(s0, 19, 2)
        | bitnum_intr(s1, 27, 1) | bitnum_intr(s0, 27, 0)) as u8;
    data[6] = (bitnum_intr(s1, 2, 7) | bitnum_intr(s0, 2, 6) | bitnum_intr(s1, 10, 5)
        | bitnum_intr(s0, 10, 4) | bitnum_intr(s1, 18, 3) | bitnum_intr(s0, 18, 2)
        | bitnum_intr(s1, 26, 1) | bitnum_intr(s0, 26, 0)) as u8;
    data[5] = (bitnum_intr(s1, 1, 7) | bitnum_intr(s0, 1, 6) | bitnum_intr(s1, 9, 5)
        | bitnum_intr(s0, 9, 4) | bitnum_intr(s1, 17, 3) | bitnum_intr(s0, 17, 2)
        | bitnum_intr(s1, 25, 1) | bitnum_intr(s0, 25, 0)) as u8;
    data[4] = (bitnum_intr(s1, 0, 7) | bitnum_intr(s0, 0, 6) | bitnum_intr(s1, 8, 5)
        | bitnum_intr(s0, 8, 4) | bitnum_intr(s1, 16, 3) | bitnum_intr(s0, 16, 2)
        | bitnum_intr(s1, 24, 1) | bitnum_intr(s0, 24, 0)) as u8;
    data
}

fn feistel(state: u32, key: &[u8; 6]) -> u32 {
    let t1 = bitnum_intl(state, 31, 0)
        | ((state & 0xf000_0000) >> 1)
        | bitnum_intl(state, 4, 5)
        | bitnum_intl(state, 3, 6)
        | ((state & 0x0f00_0000) >> 3)
        | bitnum_intl(state, 8, 11)
        | bitnum_intl(state, 7, 12)
        | ((state & 0x00f0_0000) >> 5)
        | bitnum_intl(state, 12, 17)
        | bitnum_intl(state, 11, 18)
        | ((state & 0x000f_0000) >> 7)
        | bitnum_intl(state, 16, 23);

    let t2 = bitnum_intl(state, 15, 0)
        | ((state & 0x0000_f000) << 15)
        | bitnum_intl(state, 20, 5)
        | bitnum_intl(state, 19, 6)
        | ((state & 0x0000_0f00) << 13)
        | bitnum_intl(state, 24, 11)
        | bitnum_intl(state, 23, 12)
        | ((state & 0x0000_00f0) << 11)
        | bitnum_intl(state, 28, 17)
        | bitnum_intl(state, 27, 18)
        | ((state & 0x0000_000f) << 9)
        | bitnum_intl(state, 0, 23);

    let lrg = [
        ((t1 >> 24) & 0xff) as u8 ^ key[0],
        ((t1 >> 16) & 0xff) as u8 ^ key[1],
        ((t1 >> 8) & 0xff) as u8 ^ key[2],
        ((t2 >> 24) & 0xff) as u8 ^ key[3],
        ((t2 >> 16) & 0xff) as u8 ^ key[4],
        ((t2 >> 8) & 0xff) as u8 ^ key[5],
    ];

    let s = ((SBOX[0][sbox_bit(lrg[0] >> 2)] as u32) << 28)
        | ((SBOX[1][sbox_bit(((lrg[0] & 0x03) << 4) | (lrg[1] >> 4))] as u32) << 24)
        | ((SBOX[2][sbox_bit(((lrg[1] & 0x0f) << 2) | (lrg[2] >> 6))] as u32) << 20)
        | ((SBOX[3][sbox_bit(lrg[2] & 0x3f)] as u32) << 16)
        | ((SBOX[4][sbox_bit(lrg[3] >> 2)] as u32) << 12)
        | ((SBOX[5][sbox_bit(((lrg[3] & 0x03) << 4) | (lrg[4] >> 4))] as u32) << 8)
        | ((SBOX[6][sbox_bit(((lrg[4] & 0x0f) << 2) | (lrg[5] >> 6))] as u32) << 4)
        | (SBOX[7][sbox_bit(lrg[5] & 0x3f)] as u32);

    bitnum_intl(s, 15, 0) | bitnum_intl(s, 6, 1) | bitnum_intl(s, 19, 2) | bitnum_intl(s, 20, 3)
        | bitnum_intl(s, 28, 4) | bitnum_intl(s, 11, 5) | bitnum_intl(s, 27, 6) | bitnum_intl(s, 16, 7)
        | bitnum_intl(s, 0, 8) | bitnum_intl(s, 14, 9) | bitnum_intl(s, 22, 10) | bitnum_intl(s, 25, 11)
        | bitnum_intl(s, 4, 12) | bitnum_intl(s, 17, 13) | bitnum_intl(s, 30, 14) | bitnum_intl(s, 9, 15)
        | bitnum_intl(s, 1, 16) | bitnum_intl(s, 7, 17) | bitnum_intl(s, 23, 18) | bitnum_intl(s, 13, 19)
        | bitnum_intl(s, 31, 20) | bitnum_intl(s, 26, 21) | bitnum_intl(s, 2, 22) | bitnum_intl(s, 8, 23)
        | bitnum_intl(s, 18, 24) | bitnum_intl(s, 12, 25) | bitnum_intl(s, 29, 26) | bitnum_intl(s, 5, 27)
        | bitnum_intl(s, 21, 28) | bitnum_intl(s, 10, 29) | bitnum_intl(s, 3, 30) | bitnum_intl(s, 24, 31)
}

fn des_crypt(input: [u8; 8], schedule: &[[u8; 6]; 16]) -> [u8; 8] {
    let (mut s0, mut s1) = initial_permutation(&input);
    for idx in 0..15 {
        let prev_s1 = s1;
        s1 = feistel(s1, &schedule[idx]) ^ s0;
        s0 = prev_s1;
    }
    s0 = feistel(s1, &schedule[15]) ^ s0;
    inverse_permutation(s0, s1)
}

/// QQ Music proprietary key schedule (note the famous `- 27` offset on the D half).
fn key_schedule(key: &[u8], decrypt: bool) -> [[u8; 6]; 16] {
    let mut schedule = [[0u8; 6]; 16];
    let mut c = 0u32;
    let mut d = 0u32;
    for i in 0..28 {
        c |= bitnum(key, KEY_PERM_C[i], (31 - i) as u32);
        d |= bitnum(key, KEY_PERM_D[i], (31 - i) as u32);
    }

    for i in 0..16 {
        let sh = KEY_RND_SHIFT[i];
        c = ((c << sh) | (c >> (28 - sh))) & 0xffff_fff0;
        d = ((d << sh) | (d >> (28 - sh))) & 0xffff_fff0;

        let togen = if decrypt { 15 - i } else { i };
        for j in 0..24 {
            schedule[togen][j / 8] |= bitnum_intr(c, KEY_COMPRESSION[j], (7 - (j % 8)) as u32) as u8;
        }
        for j in 24..48 {
            // Tencent's proprietary `- 27` (instead of FIPS 46-3's `- 28`)
            schedule[togen][j / 8] |=
                bitnum_intr(d, KEY_COMPRESSION[j] - 27, (7 - (j % 8)) as u32) as u8;
        }
    }
    schedule
}

fn tripledes_decrypt_blocks(data: &[u8]) -> Vec<u8> {
    let sched = [
        key_schedule(&QRC_KEY[16..24], true),
        key_schedule(&QRC_KEY[8..16], false),
        key_schedule(&QRC_KEY[0..8], true),
    ];

    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(8) {
        let mut blk: [u8; 8] = chunk.try_into().unwrap();
        blk = des_crypt(blk, &sched[0]);
        blk = des_crypt(blk, &sched[1]);
        blk = des_crypt(blk, &sched[2]);
        out.extend_from_slice(&blk);
    }
    out
}

#[cfg(test)]
fn tripledes_encrypt_blocks(data: &[u8]) -> Vec<u8> {
    let sched = [
        key_schedule(&QRC_KEY[0..8], false),
        key_schedule(&QRC_KEY[8..16], true),
        key_schedule(&QRC_KEY[16..24], false),
    ];

    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact(8) {
        let mut blk: [u8; 8] = chunk.try_into().unwrap();
        blk = des_crypt(blk, &sched[0]);
        blk = des_crypt(blk, &sched[1]);
        blk = des_crypt(blk, &sched[2]);
        out.extend_from_slice(&blk);
    }
    out
}

/// QQ Music QMC1 8x7 static seed map used to obfuscate local cached `.qrc` files.
const QMC1_SEED_MAP: [[u8; 7]; 8] = [
    [0x4a, 0xd6, 0xca, 0x90, 0x67, 0xf7, 0x52],
    [0x5e, 0x95, 0x23, 0x9f, 0x13, 0x11, 0x7e],
    [0x47, 0x74, 0x3d, 0x90, 0xaa, 0x3f, 0x51],
    [0xc6, 0x09, 0xd5, 0x9f, 0xfa, 0x66, 0xf9],
    [0xf3, 0xd6, 0xa1, 0x90, 0xa0, 0xf7, 0xf0],
    [0x1d, 0x95, 0xde, 0x9f, 0x84, 0x11, 0xf4],
    [0x0e, 0x74, 0xbb, 0x90, 0xbc, 0x3f, 0x92],
    [0x00, 0x09, 0x5b, 0x9f, 0x62, 0x66, 0xa1],
];

/// De-obfuscate QQ Music QMC1 static XOR layer (used on local cached `_qm.qrc` / `.qrc` files).
pub fn qmc1_decrypt(data: &[u8]) -> Vec<u8> {
    let mut table = [0u8; 128];
    let mut x: i32 = -1;
    let mut y: i32 = 8;
    let mut dx: i32 = 1;
    for slot in &mut table {
        let ret = if x < 0 {
            dx = 1;
            y = (8 - y) % 8;
            0xc3
        } else if x > 6 {
            dx = -1;
            y = 7 - y;
            0xd8
        } else {
            QMC1_SEED_MAP[y as usize][x as usize]
        };
        x += dx;
        *slot = ret;
    }

    data.iter()
        .enumerate()
        .map(|(i, &b)| {
            let idx = if i > 0x7fff { i % 0x7fff } else { i };
            b ^ table[idx % 128]
        })
        .collect()
}

const MAX_QRC_BYTES: usize = 4 * 1024 * 1024;
const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

fn bounded_xml(input: impl Read, limit: u64) -> Option<String> {
    let mut xml = String::new();
    let size = input.take(limit + 1).read_to_string(&mut xml).ok()?;
    if size == 0 || size as u64 > limit { return None; }
    Some(xml)
}

#[test]
fn reject_expanded_lyrics_over_budget() {
    assert_eq!(bounded_xml(&b"abc"[..], 3).as_deref(), Some("abc"));
    assert!(bounded_xml(std::io::repeat(b'a'), 8).is_none());
}

fn try_3des_zlib(data: &[u8]) -> Option<String> {
    let aligned_len = (data.len() / 8) * 8;
    if aligned_len < 8 {
        return None;
    }
    // Check the RFC 1950 header before spending CPU on a full invalid stream.
    let header = tripledes_decrypt_blocks(&data[..8]);
    if header[0] & 15 != 8 || header[0] >> 4 > 7
        || u16::from_be_bytes([header[0], header[1]]) % 31 != 0 {
        return None;
    }
    let decrypted = tripledes_decrypt_blocks(&data[..aligned_len]);
    let xml = bounded_xml(ZlibDecoder::new(decrypted.as_slice()), MAX_XML_BYTES)?;
    Some(xml.trim_start_matches('\u{feff}').to_string())
}

/// Decrypt a hex-encoded QRC payload from QQ Music API (`lyric`, `trans`, or `roma` fields).
pub fn decrypt_qrc_hex(hex_str: &str) -> Result<String, String> {
    if hex_str.len() > 2 * MAX_QRC_BYTES { return Err("QRC too large".into()); }
    let cleaned = hex_str.trim();
    if cleaned.is_empty() {
        return Ok(String::new());
    }
    if cleaned.starts_with('[') || cleaned.starts_with("<?xml") || cleaned.starts_with("<QrcInfos") {
        return Ok(cleaned.to_string());
    }
    let bytes = hex::decode(cleaned).map_err(|e| format!("QRC Hex 解码失败: {e}"))?;
    decrypt_qrc_bytes(&bytes)
}

/// Decrypt raw QRC bytes, automatically supporting:
/// 1. Plaintext UTF-8 QRC / XML / LRC
/// 2. ASCII hex-encoded encrypted QRC (from QQ Music API)
/// 3. QQ Music PC local cache `.qrc` (`QMC1 static XOR` -> 11-byte `[offset:0]\n` header -> `3DES` -> `Zlib`)
/// 4. Raw `3DES + Zlib` bytes (with or without an 11-byte header)
pub fn decrypt_qrc_bytes(raw: &[u8]) -> Result<String, String> {
    if raw.len() > MAX_QRC_BYTES { return Err("QRC too large".into()); }
    if raw.is_empty() {
        return Ok(String::new());
    }

    // 1. Plaintext UTF-8 or ASCII hex payload
    if let Ok(as_text) = std::str::from_utf8(raw) {
        let trimmed = as_text.trim_start_matches('\u{feff}').trim();
        if trimmed.starts_with('[')
            || trimmed.starts_with("<?xml")
            || trimmed.starts_with("<QrcInfos")
            || trimmed.contains("LyricContent=")
        {
            return Ok(trimmed.to_string());
        }
        if trimmed.len() >= 16
            && trimmed.len() % 2 == 0
            && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
        {
            if let Ok(decoded) = hex::decode(trimmed) {
                if let Some(res) = try_3des_zlib(&decoded) {
                    return Ok(res);
                }
            }
        }
    }

    // 2. QQ Music local cache format: QMC1 static XOR + 11-byte `[offset:0]\n` header + 3DES + Zlib
    let qmc1 = qmc1_decrypt(raw);
    if qmc1.starts_with(b"[offset:") {
        if let Some(nl) = qmc1.iter().position(|&b| b == b'\n') {
            if let Some(res) = try_3des_zlib(&qmc1[nl + 1..]) {
                return Ok(res);
            }
        }
    }
    if qmc1.len() > 11 {
        if let Some(res) = try_3des_zlib(&qmc1[11..]) {
            return Ok(res);
        }
    }
    if let Some(res) = try_3des_zlib(&qmc1) {
        return Ok(res);
    }

    // 3. Raw 3DES + Zlib (with optional 11-byte prefix)
    if raw.len() > 11 && raw.len() % 8 != 0 && (raw.len() - 11) % 8 == 0 {
        if let Some(res) = try_3des_zlib(&raw[11..]) {
            return Ok(res);
        }
    }
    if let Some(res) = try_3des_zlib(raw) {
        return Ok(res);
    }
    if raw.len() > 11 {
        if let Some(res) = try_3des_zlib(&raw[11..]) {
            return Ok(res);
        }
    }

    Err("QRC 解密失败：未能识别为有效的本地加密 QRC（QMC1/3DES/Zlib）或明文格式".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;

    #[test]
    fn test_qrc_roundtrip_custom_des() {
        let sample_xml = r#"<?xml version="1.0" encoding="utf-8"?><QrcInfos><LyricInfo><Lyric_1 LyricType="1" LyricContent="[1000,2000]沈(1000,500)む(1500,500)"/></LyricInfo></QrcInfos>"#;
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(sample_xml.as_bytes()).unwrap();
        let mut compressed = encoder.finish().unwrap();
        while compressed.len() % 8 != 0 {
            compressed.push(0);
        }

        let encrypted = tripledes_encrypt_blocks(&compressed);
        let hex_payload = hex::encode_upper(&encrypted);
        let decrypted = decrypt_qrc_hex(&hex_payload).expect("should decrypt");
        assert_eq!(decrypted, sample_xml);

        // Also test local QQ Music cache roundtrip: `[offset:0]\n` + 3DES + QMC1 XOR
        let mut local_plain = Vec::from(&b"[offset:0]\n"[..]);
        local_plain.extend_from_slice(&encrypted);
        let local_encrypted = qmc1_decrypt(&local_plain); // XOR is symmetric
        assert_eq!(
            &local_encrypted[..11],
            &[0x98, 0x25, 0xb0, 0xac, 0xe3, 0x02, 0x83, 0x68, 0xe8, 0xfc, 0x6c]
        );
        let local_decrypted = decrypt_qrc_bytes(&local_encrypted).expect("should decrypt local qrc");
        assert_eq!(local_decrypted, sample_xml);
    }

    #[test]
    fn test_decrypt_external_qrc_sample_if_env_set() {
        let Ok(path) = std::env::var("LRCSTUDIO_TEST_QRC") else {
            return;
        };
        let bytes = std::fs::read(&path).expect("failed to read sample qrc");
        let sample = crate::commands::decrypt_local_qrc(bytes).expect("failed to import QRC");
        let content = sample.content;
        if !crate::sources::qqmusic::looks_like_qrc(&content) {
            let rows = crate::model::lrc::parse_companion_lrc(&content);
            assert!(!rows.is_empty());
            println!("companion lines={} last_ms={}", rows.len(), rows.last().unwrap().0);
            return;
        }
        let lines = crate::sources::qqmusic::parse_qrc_content(&content);
        assert!(!lines.is_empty(), "decrypted qrc yielded 0 lines");
        println!("lines={} first_ms={} last_ms={} quoted_lines={:?}",
            lines.len(), lines[0].start_ms,
            lines.last().unwrap().start_ms,
            lines.iter().filter(|l| l.text.contains('"')).map(|l| l.start_ms).collect::<Vec<_>>());
    }
}
