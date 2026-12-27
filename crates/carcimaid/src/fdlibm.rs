//! `Math.acos` and `Math.atan2` as V8 computes them: a port of the parts of
//! Sun's fdlibm it takes them from (`e_acos.c`, `s_atan.c`, `e_atan2.c`).
//!
//! The standard library's functions come from the platform and differ from
//! these in the last digit now and then. Where the results feed an iteration
//! that stops at a tolerance, that shows, and differently on each platform.
//!
//! fdlibm carries this notice:
//!
//! > Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
//! >
//! > Developed at SunSoft, a Sun Microsystems, Inc. business.
//! > Permission to use, copy, modify, and distribute this
//! > software is freely granted, provided that this notice
//! > is preserved.

use std::f64::consts::{FRAC_PI_2 as PIO2_HI, FRAC_PI_4, PI};

const PIO2_LO: f64 = 6.123_233_995_736_766e-17;
const PI_LO: f64 = 1.224_646_799_147_353_2e-16;

fn high_word(x: f64) -> u32 {
    (x.to_bits() >> 32) as u32
}

/// `x` with the low word of its bits cleared.
fn clear_low_word(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0xffff_ffff_0000_0000)
}

/// `Math.acos`.
pub(crate) fn acos(x: f64) -> f64 {
    // The rational approximation of (asin(x) - x) / x³, given x².
    let r = |z: f64| {
        let p = z
            * (1.666_666_666_666_666_6e-1
                + z * (-3.255_658_186_224_009e-1
                    + z * (2.012_125_321_348_629_3e-1
                        + z * (-4.005_553_450_067_941e-2
                            + z * (7.915_349_942_898_145e-4 + z * 3.479_331_075_960_212e-5)))));
        let q = 1.0
            + z * (-2.403_394_911_734_414
                + z * (2.020_945_760_233_505_7
                    + z * (-6.882_839_716_054_533e-1 + z * 7.703_815_055_590_194e-2)));
        p / q
    };
    let ix = high_word(x) & 0x7fff_ffff;
    if x.abs() >= 1.0 || x.is_nan() {
        return match x {
            1.0 => 0.0,
            -1.0 => PI + 2.0 * PIO2_LO,
            _ => f64::NAN,
        };
    }
    if ix < 0x3fe0_0000 {
        // |x| < 0.5
        if ix <= 0x3c60_0000 {
            return PIO2_HI + PIO2_LO;
        }
        return PIO2_HI - (x - (PIO2_LO - x * r(x * x)));
    }
    if x < 0.0 {
        let z = (1.0 + x) * 0.5;
        let s = z.sqrt();
        let w = r(z) * s - PIO2_LO;
        return PI - 2.0 * (s + w);
    }
    let z = (1.0 - x) * 0.5;
    let s = z.sqrt();
    let df = clear_low_word(s);
    let c = (z - df * df) / (s + df);
    let w = r(z) * s + c;
    2.0 * (df + w)
}

/// `Math.atan` of `x >= 0`, which is all [`atan2`] needs.
fn atan(x: f64) -> f64 {
    const HI: [f64; 4] = [
        4.636_476_090_008_061e-1,
        FRAC_PI_4,
        9.827_937_232_473_29e-1,
        PIO2_HI,
    ];
    const LO: [f64; 4] = [
        2.269_877_745_296_168_7e-17,
        3.061_616_997_868_383e-17,
        1.390_331_103_123_099_8e-17,
        PIO2_LO,
    ];
    const T: [f64; 11] = [
        3.333_333_333_333_293e-1,
        -1.999_999_999_987_648_3e-1,
        1.428_571_427_250_346_6e-1,
        -1.111_111_040_546_235_6e-1,
        9.090_887_133_436_507e-2,
        -7.691_876_205_044_83e-2,
        6.661_073_137_387_531e-2,
        -5.833_570_133_790_573_5e-2,
        4.976_877_994_615_932_4e-2,
        -3.653_157_274_421_691_6e-2,
        1.628_582_011_536_578_2e-2,
    ];
    if x.is_nan() {
        return x;
    }
    let ix = high_word(x) & 0x7fff_ffff;
    if ix >= 0x4410_0000 {
        return HI[3] + LO[3];
    }
    let (x, id) = if ix < 0x3fdc_0000 {
        if ix < 0x3e40_0000 {
            return x;
        }
        (x, None)
    } else if ix < 0x3fe6_0000 {
        ((2.0 * x - 1.0) / (2.0 + x), Some(0))
    } else if ix < 0x3ff3_0000 {
        ((x - 1.0) / (x + 1.0), Some(1))
    } else if ix < 0x4003_8000 {
        ((x - 1.5) / (1.0 + 1.5 * x), Some(2))
    } else {
        (-1.0 / x, Some(3))
    };
    let z = x * x;
    let w = z * z;
    let s1 = z * (T[0] + w * (T[2] + w * (T[4] + w * (T[6] + w * (T[8] + w * T[10])))));
    let s2 = w * (T[1] + w * (T[3] + w * (T[5] + w * (T[7] + w * T[9]))));
    match id {
        None => x - x * (s1 + s2),
        Some(id) => HI[id] - ((x * (s1 + s2) - LO[id]) - x),
    }
}

/// `Math.atan2`.
pub(crate) fn atan2(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 1.0 {
        return atan(y.abs()).copysign(y);
    }
    // Zeros and infinities are exact cases, the same everywhere.
    if x == 0.0 || y == 0.0 || x.is_infinite() || y.is_infinite() {
        return y.atan2(x);
    }
    let k = (high_word(y) & 0x7fff_ffff) as i32 - (high_word(x) & 0x7fff_ffff) as i32;
    let k = k >> 20;
    let mut negative_x = x < 0.0;
    let z = if k > 60 {
        negative_x = false;
        PIO2_HI + 0.5 * PI_LO
    } else if negative_x && k < -60 {
        0.0
    } else {
        atan((y / x).abs())
    };
    let z = if negative_x { PI - (z - PI_LO) } else { z };
    z.copysign(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the values the oracle's Chromium gives, which are not always
    /// the nearest ones: x, y, acos(x) and atan2(x, y) on a line, as the
    /// hexadecimal digits of their bits.
    #[test]
    fn agrees_with_v8() {
        for line in include_str!("../resources/fdlibm-v8.tsv").lines() {
            let v: Vec<f64> = line
                .split('\t')
                .map(|h| f64::from_bits(u64::from_str_radix(h, 16).unwrap()))
                .collect();
            assert_eq!(acos(v[0]).to_bits(), v[2].to_bits(), "acos({})", v[0]);
            assert_eq!(
                atan2(v[0], v[1]).to_bits(),
                v[3].to_bits(),
                "atan2({}, {})",
                v[0],
                v[1]
            );
        }
    }

    #[test]
    fn handles_the_ends_of_the_range() {
        assert_eq!(acos(1.0), 0.0);
        assert_eq!(acos(-1.0), PI);
        assert!(acos(1.0000001).is_nan() && acos(f64::NAN).is_nan());
        assert_eq!(atan2(0.0, -1.0), PI);
        assert_eq!(atan2(-2.0, 0.0), -PI / 2.0);
        assert!(atan2(f64::NAN, 1.0).is_nan());
    }
}
