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
pub(crate) struct Score {
    negative: bool,
    exponent: Integer,
    digits: Vec<u8>,
}

impl Score {
    pub fn parse(raw: &str) -> Result<Self, Error> {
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
}

impl Ord for Score {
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
impl PartialOrd for Score {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(crate) fn compare_scores(left: &str, right: &str) -> Ordering {
    if let (Ok(a), Ok(b)) = (left.parse::<i64>(), right.parse::<i64>()) {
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
            }
        }
        for (left, right) in [
            ("-0.0", "0"),
            ("20e1", "200.00"),
            ("0.001", "1e-3"),
            ("10e9999999999999999999999", "1e10000000000000000000000"),
        ] {
            assert_eq!(Score::parse(left).unwrap(), Score::parse(right).unwrap());
        }
    }
}
