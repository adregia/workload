//! Exact decimal arithmetic for weights and increments, avoiding binary
//! floating-point rounding when adding values like `2.5` and `102.5`.
//!
//! # Rules
//!
//! - Sums and differences are exact. Values requiring more than 38 significant
//!   digits aren't computed. (Our own choice.)
//! - **(observed)** Numbers are formatted in the shortest form that preserves
//!   their value: `105`, `102.5`, and `62.5` (never `105.0` or `102.50`), and
//!   `-5` for negative values.

use std::fmt;

use crate::Decimal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Amount {
    units: i128,
    scale: u32,
}

impl Amount {
    pub(crate) const ZERO: Self = Self { units: 0, scale: 0 };

    fn new(mut units: i128, mut scale: u32) -> Self {
        while scale > 0 && units % 10 == 0 {
            units /= 10;
            scale -= 1;
        }
        Self { units, scale }
    }

    fn parse(text: &str) -> Option<Self> {
        let (negative, digits) = match text.strip_prefix('-') {
            Some(digits) => (true, digits),
            None => (false, text),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let scale = u32::try_from(fraction.len()).unwrap_or(u32::MAX);
        let mut units: i128 = 0;
        for digit in whole.bytes().chain(fraction.bytes()) {
            units = units
                .checked_mul(10)?
                .checked_add(i128::from(digit - b'0'))?;
        }
        let units = if negative { -units } else { units };
        Some(Self::new(units, scale))
    }

    pub(crate) fn of(decimal: &Decimal) -> Option<Self> {
        Self::parse(decimal.as_str())
    }

    fn aligned(self, other: Self) -> Option<(i128, i128, u32)> {
        let scale = self.scale.max(other.scale);
        let widen = |amount: Self| {
            let factor = 10_i128.checked_pow(scale - amount.scale)?;
            amount.units.checked_mul(factor)
        };
        Some((widen(self)?, widen(other)?, scale))
    }

    pub(crate) fn plus(self, other: Self) -> Option<Self> {
        let (left, right, scale) = self.aligned(other)?;
        Some(Self::new(left.checked_add(right)?, scale))
    }

    pub(crate) fn minus(self, other: Self) -> Option<Self> {
        let (left, right, scale) = self.aligned(other)?;
        Some(Self::new(left.checked_sub(right)?, scale))
    }

    pub(crate) fn is_zero(self) -> bool {
        self.units == 0
    }

    pub(crate) fn is_positive(self) -> bool {
        self.units > 0
    }

    pub(crate) fn is_whole_halves(self) -> bool {
        self.scale == 0 || self.scale == 1 && self.units % 5 == 0
    }

    pub(crate) fn to_decimal(self) -> Decimal {
        Decimal::new(&self.to_string())
    }
}

impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.units < 0 { "-" } else { "" };
        let digits = self.units.unsigned_abs().to_string();
        let scale = usize::try_from(self.scale).unwrap_or(usize::MAX);
        if scale == 0 {
            return write!(f, "{sign}{digits}");
        }
        let digits = format!("{digits:0>width$}", width = scale + 1);
        let (whole, fraction) = digits.split_at(digits.len() - scale);
        write!(f, "{sign}{whole}.{fraction}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(text: &str) -> Amount {
        Amount::parse(text).expect("the amount has few enough digits")
    }

    #[test]
    fn an_amount_prints_in_its_shortest_form() {
        let cases = [
            ("105", "105"),
            ("105.0", "105"),
            ("102.50", "102.5"),
            (".5", "0.5"),
            ("0.05", "0.05"),
            ("-2.5", "-2.5"),
            ("-0", "0"),
            ("-0.0", "0"),
            ("007", "7"),
        ];
        for (written, shortest) in cases {
            assert_eq!(amount(written).to_string(), shortest, "{written}");
            assert_eq!(amount(written).to_decimal().as_str(), shortest);
        }
        assert_eq!(Amount::of(&Decimal::new("62.50")), Some(amount("62.5")));
    }

    #[test]
    fn sums_and_differences_are_exact() {
        assert_eq!(amount("102.5").plus(amount("2.5")), Some(amount("105")));
        assert_eq!(amount("101.37").plus(amount("1")), Some(amount("102.37")));
        assert_eq!(amount("0.1").plus(amount("0.2")), Some(amount("0.3")));
        assert_eq!(amount("5").minus(amount("10")), Some(amount("-5")));
        assert_eq!(amount("60").minus(amount("60.0")), Some(Amount::ZERO));
        assert_eq!(amount("0").minus(amount("-2.5")), Some(amount("2.5")));
        assert_eq!(amount("0.50").minus(amount("0.5")), Some(Amount::ZERO));
    }

    #[test]
    fn an_amount_too_large_to_compute_is_none() {
        let digits = "9".repeat(38);
        assert!(Amount::parse(&digits).is_some());
        assert_eq!(Amount::parse(&"9".repeat(40)), None);
        let past_the_top = (i128::MAX.unsigned_abs() + 1).to_string();
        assert_eq!(Amount::parse(&past_the_top), None);
        let large = amount(&digits);
        assert_eq!(large.plus(large), None);
        assert_eq!(large.plus(amount("0.5")), None);
        assert_eq!(amount("0.5").plus(large), None);
        assert_eq!(amount(&format!("-{digits}")).minus(large), None);
        assert_eq!(amount("0.5").minus(large), None);
        assert_eq!(large.minus(amount("0.5")), None);
        let tiny = amount(&format!("0.{}1", "0".repeat(39)));
        assert_eq!(tiny.to_string().len(), 42);
        assert_eq!(tiny.plus(amount("1")), None);
    }

    #[test]
    fn an_amount_knows_its_sign_and_counts_its_halves() {
        assert!(amount("0").is_zero());
        assert!(amount("0.5").is_positive());
        assert!(!amount("-0.5").is_positive());
        assert!(!amount("0").is_positive());
        for halves in ["1", "2.5", "-0.5", "10"] {
            assert!(amount(halves).is_whole_halves(), "{halves}");
        }
        for other in ["0.3", "0.25", "1.1"] {
            assert!(!amount(other).is_whole_halves(), "{other}");
        }
    }
}
