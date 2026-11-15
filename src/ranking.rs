//! Exact ordering of source JSON scores without converting them to floating point.

use crate::{Error, LookupHit};
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Integer {
    negative: bool,
    digits: Vec<u8>,
}

impl Integer {
    fn new(text: &str) -> Self {
        let digits = text.trim_start_matches(['-', '+']).trim_start_matches('0');
        Self {
            negative: text.starts_with('-') && !digits.is_empty(),
            digits: digits.bytes().map(|b| b - b'0').collect(),
        }
    }

    fn abs_cmp(&self, other: &Self) -> Ordering {
        self.digits
            .len()
            .cmp(&other.digits.len())
            .then_with(|| self.digits.cmp(&other.digits))
    }

    fn add(self, other: Self) -> Self {
        let same_sign = self.negative == other.negative;
        let (large, small) = if self.abs_cmp(&other).is_lt() {
            (other, self)
        } else {
            (self, other)
        };
        let mut digits = Vec::with_capacity(large.digits.len() + 1);
        let mut carry = 0i16;
        let mut rhs_digits = small.digits.iter().rev();
        for &digit in large.digits.iter().rev() {
            let rhs = rhs_digits.next().copied().unwrap_or(0) as i16;
            let value = digit as i16 + carry + if same_sign { rhs } else { -rhs };
            digits.push(value.rem_euclid(10) as u8);
            carry = value.div_euclid(10);
        }
        if carry > 0 {
            digits.push(carry as u8);
        }
        while digits.last() == Some(&0) {
            digits.pop();
        }
        digits.reverse();
        Self {
            negative: large.negative && !digits.is_empty(),
            digits,
        }
    }
}

impl Ord for Integer {
    fn cmp(&self, other: &Self) -> Ordering {
        other.negative.cmp(&self.negative).then_with(|| {
            let order = self.abs_cmp(other);
            if self.negative {
                order.reverse()
            } else {
                order
            }
        })
    }
}
impl PartialOrd for Integer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DecimalScore {
    negative: bool,
    exponent: Integer,
    digits: Vec<u8>,
}

impl DecimalScore {
    fn parse(raw: &str) -> Result<Self, Error> {
        let raw = raw.trim();
        let _: serde_json::Number = serde_json::from_str(raw)
            .map_err(|_| Error::InvalidStore("invalid dictionary score".into()))?;
        let unsigned = raw.trim_start_matches('-');
        let (mantissa, exponent) = unsigned.split_once(['e', 'E']).unwrap_or((unsigned, "0"));
        let before_dot = mantissa.find('.').unwrap_or(mantissa.len());
        let digits: Vec<u8> = mantissa.bytes().filter(|&b| b != b'.').collect();
        let leading = digits.iter().take_while(|&&b| b == b'0').count();
        let mut significant = digits[leading..].to_vec();
        while significant.last() == Some(&b'0') {
            significant.pop();
        }
        let zero = significant.is_empty();
        let shift = before_dot as i128 - leading as i128;
        Ok(Self {
            negative: raw.starts_with('-') && !zero,
            exponent: if zero {
                Integer::new("0")
            } else {
                Integer::new(exponent).add(Integer::new(&shift.to_string()))
            },
            digits: significant,
        })
    }

    fn from_i64(value: i64) -> Self {
        if value == 0 {
            return Self {
                negative: false,
                exponent: Integer {
                    negative: false,
                    digits: Vec::new(),
                },
                digits: Vec::new(),
            };
        }
        let mut digits = value.unsigned_abs().to_string().into_bytes();
        let len = digits.len();
        while digits.last() == Some(&b'0') {
            digits.pop();
        }
        Self {
            negative: value < 0,
            exponent: Integer::new(&len.to_string()),
            digits,
        }
    }
}

impl Ord for DecimalScore {
    fn cmp(&self, other: &Self) -> Ordering {
        other.negative.cmp(&self.negative).then_with(|| {
            let order = (!self.digits.is_empty())
                .cmp(&(!other.digits.is_empty()))
                .then_with(|| self.exponent.cmp(&other.exponent))
                .then_with(|| self.digits.cmp(&other.digits));
            if self.negative {
                order.reverse()
            } else {
                order
            }
        })
    }
}
impl PartialOrd for DecimalScore {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn parse_json_i64(raw: &str) -> Option<i64> {
    let unsigned = raw.strip_prefix('-').unwrap_or(raw);
    let valid_json_int = match unsigned.as_bytes() {
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(|b| b.is_ascii_digit()),
        _ => false,
    };
    if !valid_json_int {
        return None;
    }
    raw.parse::<i64>().ok()
}

#[derive(Debug, Clone)]
pub(crate) enum Score {
    Int(i64),
    Decimal(DecimalScore),
}

impl Score {
    pub(crate) fn parse(raw: &str) -> Result<Self, Error> {
        let raw = raw.trim();
        if let Some(value) = parse_json_i64(raw) {
            return Ok(Self::Int(value));
        }
        DecimalScore::parse(raw).map(Self::Decimal)
    }
}

impl Ord for Score {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            (Self::Decimal(a), Self::Decimal(b)) => a.cmp(b),
            (Self::Int(a), Self::Decimal(b)) => DecimalScore::from_i64(*a).cmp(b),
            (Self::Decimal(a), Self::Int(b)) => a.cmp(&DecimalScore::from_i64(*b)),
        }
    }
}
impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Score {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Score {}

#[cfg(any(feature = "import", test))]
pub(crate) fn encode_storage_score(raw: &str) -> Result<(i64, Option<&str>), Error> {
    let raw = raw.trim();
    if let Some(value) = parse_json_i64(raw)
        && value > i64::MIN
        && value < i64::MAX
    {
        return Ok((value, None));
    }
    let dec = DecimalScore::parse(raw)?;
    if dec.digits.is_empty() {
        return Ok((0, None));
    }
    if dec.exponent.negative || dec.exponent.digits.is_empty() {
        let floor = if dec.negative { -1 } else { 0 };
        return Ok((floor, Some(raw)));
    }
    if dec.exponent.digits.len() > 2 {
        let clamped = if dec.negative { i64::MIN } else { i64::MAX };
        return Ok((clamped, Some(raw)));
    }
    let exp: usize = dec
        .exponent
        .digits
        .iter()
        .fold(0usize, |acc, &d| acc * 10 + d as usize);
    if exp > 19 {
        let clamped = if dec.negative { i64::MIN } else { i64::MAX };
        return Ok((clamped, Some(raw)));
    }
    let mut abs_int: u128 = 0;
    for i in 0..exp {
        let digit = dec.digits.get(i).copied().map_or(0, |b| b - b'0');
        abs_int = abs_int * 10 + digit as u128;
    }
    let has_frac = dec.digits.len() > exp;
    if !dec.negative {
        if abs_int >= i64::MAX as u128 {
            Ok((i64::MAX, Some(raw)))
        } else if !has_frac {
            Ok((abs_int as i64, None))
        } else {
            Ok((abs_int as i64, Some(raw)))
        }
    } else {
        let floor = -(abs_int as i128) - i128::from(has_frac);
        if floor <= i64::MIN as i128 {
            Ok((i64::MIN, Some(raw)))
        } else if !has_frac {
            Ok((floor as i64, None))
        } else {
            Ok((floor as i64, Some(raw)))
        }
    }
}

pub(crate) fn compare_scores(left: &str, right: &str) -> Ordering {
    if let (Some(a), Some(b)) = (parse_json_i64(left.trim()), parse_json_i64(right.trim())) {
        return a.cmp(&b);
    }
    match (Score::parse(left), Score::parse(right)) {
        (Ok(a), Ok(b)) => a.cmp(&b),
        (Ok(_), Err(_)) => Ordering::Greater,
        (Err(_), Ok(_)) => Ordering::Less,
        (Err(_), Err(_)) => left.cmp(right),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RankedHit {
    pub hit: LookupHit,
    pub score: Score,
    pub dictionary_order: usize,
    pub frequency: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::assert_matches;

    #[test]
    fn orders_json_scores_exactly_including_large_integers_and_exponents() {
        let ordered = [
            "-1e9999999999999999999999",
            "-200",
            "-0.01",
            "0",
            "1e-9999999999999999999999",
            "0.01",
            "99",
            "199.9",
            "200",
            "9007199254740992",
            "9007199254740993",
            "9e9999999999999999999998",
            "1e9999999999999999999999",
        ];
        for (i, left) in ordered.iter().enumerate() {
            for (j, right) in ordered.iter().enumerate() {
                assert_eq!(compare_scores(left, right), i.cmp(&j), "{left} vs {right}");
                let (li, ls) = encode_storage_score(left).unwrap();
                let (ri, rs) = encode_storage_score(right).unwrap();
                let storage_cmp = li
                    .cmp(&ri)
                    .then_with(|| ls.is_some().cmp(&rs.is_some()))
                    .then_with(|| match (ls, rs) {
                        (Some(a), Some(b)) => compare_scores(a, b),
                        _ => Ordering::Equal,
                    });
                assert_eq!(storage_cmp, i.cmp(&j), "storage {left} vs {right}");
            }
        }
        for (left, right) in [
            ("-0.0", "0"),
            ("-0", "0"),
            ("20e1", "200.00"),
            ("0.001", "1e-3"),
            ("10e9999999999999999999999", "1e10000000000000000000000"),
        ] {
            assert_eq!(Score::parse(left).unwrap(), Score::parse(right).unwrap());
        }
        assert_matches!(Score::parse("0").unwrap(), Score::Int(0));
        assert_matches!(Score::parse("-200").unwrap(), Score::Int(-200));
        assert_matches!(Score::parse("200.0").unwrap(), Score::Decimal(_));
        assert_eq!(encode_storage_score("200.00").unwrap(), (200, None));
        assert_eq!(encode_storage_score("-1.25").unwrap(), (-2, Some("-1.25")));
        for invalid in ["", "+1", "01", "-01", "NaN"] {
            assert!(Score::parse(invalid).is_err(), "{invalid}");
        }
    }
}
