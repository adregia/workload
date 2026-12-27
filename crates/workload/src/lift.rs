//! Weight arithmetic that depends on the athlete's settings: turning
//! percentages into weights, converting between units, and rounding to a weight
//! the athlete can load.
//!
//! # Rules
//!
//! - **(observed)** Converting between units uses `1kg = 2.205lb` and rounds to
//!   the nearest half of the new unit, with ties going up. A weight already in
//!   the unit isn't rounded.
//! - **(observed)** A percentage is taken of the one-rep max, converted to the
//!   athlete's unit first. The result isn't rounded.
//! - **(observed)** The one-rep max is that of the exercise's marked variant,
//!   or of its first one when none is marked.
//! - **(observed)** A loadable weight is the nearest multiple of the rounding
//!   increment, with ties going up, after converting the weight to the
//!   athlete's unit. With no increment, every weight is loadable as it is.
//!   (Our own choice: upstream then rounds to what the athlete's equipment can
//!   load, which Workload's settings don't describe.)
//! - **(observed)** Amounts are IEEE 754 `f64` values, rounded only when
//!   written: to the nearest hundredth of the exact binary value, with ties
//!   going away from 0. The order of the operations is therefore part of the
//!   rules.
//! - Amounts of 10^15 or more aren't written. (Our own choice.)

use crate::settings::AthleteSettings;
use crate::{Decimal, Header, LoadUnit, ResolvedExercise, Variant, WeightUnit};

const POUNDS_PER_KILOGRAM: f64 = 2.205;
const TOO_LARGE: f64 = 1e15;

/// An amount in a unit, which may be a percentage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Quantity {
    value: f64,
    unit: LoadUnit,
}

impl Quantity {
    pub(crate) fn of(amount: &Decimal, unit: LoadUnit) -> Self {
        let value = amount.to_f64();
        Self { value, unit }
    }

    pub(crate) fn is_zero(self) -> bool {
        self.value == 0.0
    }

    pub(crate) fn is_percentage(self) -> bool {
        self.unit == LoadUnit::Percent
    }

    fn to(self, unit: LoadUnit) -> Self {
        let value = match (self.unit, unit) {
            (LoadUnit::Pounds, LoadUnit::Kilograms) => self.value / POUNDS_PER_KILOGRAM,
            (LoadUnit::Kilograms, LoadUnit::Pounds) => self.value * POUNDS_PER_KILOGRAM,
            _ => return self,
        };
        let value = nearest(value, 0.5);
        Self { value, unit }
    }

    /// The sum, in the unit of `self`.
    pub(crate) fn plus(self, other: Self) -> Self {
        let value = self.value + other.to(self.unit).value;
        Self { value, ..self }
    }

    /// The difference, in the unit of `self`.
    pub(crate) fn minus(self, other: Self) -> Self {
        let value = self.value - other.to(self.unit).value;
        Self { value, ..self }
    }

    pub(crate) fn negated(self) -> Self {
        let value = -self.value;
        Self { value, ..self }
    }

    /// The amount as written, or `None` when it's too large.
    pub(crate) fn written(self) -> Option<(Decimal, LoadUnit)> {
        if self.value.is_nan() || self.value.abs() >= TOO_LARGE {
            return None;
        }
        // An `f64` is halfway between two hundredths only at an odd eighth.
        // Formatting would round some of those towards 0.
        let eighths = self.value.abs().fract() * 8.0;
        let hundredths = if eighths % 2.0 == 1.0 {
            let sign = if self.value < 0.0 { "-" } else { "" };
            let whole = self.value.abs().trunc();
            format!("{sign}{whole}.{}", (eighths * 12.5).ceil())
        } else {
            format!("{:.2}", self.value)
        };
        let shortest = hundredths.trim_end_matches('0').trim_end_matches('.');
        let shortest = if shortest == "-0" { "0" } else { shortest };
        Some((Decimal::new(shortest), self.unit))
    }
}

fn nearest(value: f64, step: f64) -> f64 {
    (value / step + 0.5).floor() * step
}

/// The athlete's settings resolved for one exercise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lift {
    unit: LoadUnit,
    one_rep_max: Option<Quantity>,
    rounding: Option<f64>,
}

impl Lift {
    pub(crate) fn of(exercise: &ResolvedExercise<'_>, settings: &AthleteSettings) -> Self {
        let variants = exercise.entry().header().map_or(&[][..], Header::variants);
        let current = variants.iter().position(Variant::is_current).unwrap_or(0);
        let identity = exercise.identity();
        let name = &identity.names()[current];
        let found = settings.exercise(name, identity.equipment()[current].as_deref());
        let unit = load_unit(settings.unit());
        let one_rep_max = found.and_then(|found| found.one_rep_max());
        let one_rep_max = one_rep_max
            .map(|weight| Quantity::of(weight.amount(), load_unit(weight.unit())).to(unit));
        Self {
            unit,
            one_rep_max,
            rounding: found.and_then(|found| Some(found.rounding()?.to_f64())),
        }
    }

    /// No weight, in the athlete's unit.
    pub(crate) fn nothing(&self) -> Quantity {
        Quantity {
            value: 0.0,
            unit: self.unit,
        }
    }

    /// `amount` as a weight, or `None` when it's a percentage and the one-rep
    /// max isn't known.
    pub(crate) fn weight(&self, amount: Quantity) -> Option<Quantity> {
        if !amount.is_percentage() {
            return Some(amount);
        }
        let max = self.one_rep_max?;
        let value = max.value * (amount.value / 100.0);
        Some(Quantity { value, ..max })
    }

    /// The loadable weight nearest to `weight`.
    pub(crate) fn loadable(&self, weight: Quantity) -> Quantity {
        let Some(step) = self.rounding else {
            return weight;
        };
        let value = nearest(weight.to(self.unit).value, step);
        Quantity {
            value,
            unit: self.unit,
        }
    }
}

pub(crate) fn load_unit(unit: WeightUnit) -> LoadUnit {
    match unit {
        WeightUnit::Pounds => LoadUnit::Pounds,
        WeightUnit::Kilograms => LoadUnit::Kilograms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quantity(value: f64, unit: LoadUnit) -> Quantity {
        Quantity { value, unit }
    }

    fn shown(quantity: Quantity) -> String {
        let (amount, unit) = quantity.written().expect("the amount is small enough");
        format!("{amount}{unit}")
    }

    use LoadUnit::{Kilograms, Percent, Pounds};

    #[test]
    fn converting_rounds_to_the_nearest_half_and_the_same_unit_keeps_the_amount() {
        let cases = [
            (quantity(100.0, Kilograms), Pounds, "220.5lb"),
            (quantity(135.5, Kilograms), Pounds, "299lb"),
            (quantity(5.0, Pounds), Kilograms, "2.5kg"),
            (quantity(0.3, Pounds), Kilograms, "0kg"),
            (quantity(61.3, Kilograms), Kilograms, "61.3kg"),
        ];
        for (from, unit, expected) in cases {
            assert_eq!(shown(from.to(unit)), expected);
        }
    }

    #[test]
    fn an_amount_is_written_to_the_nearest_hundredth_of_its_binary_value() {
        let cases = [
            (45.5 * 1.01, "45.95lb"),
            (99.125, "99.13lb"),
            (99.375, "99.38lb"),
            (-99.125, "-99.13lb"),
            (99.625, "99.63lb"),
            (99.875, "99.88lb"),
            (0.125, "0.13lb"),
            (-0.125, "-0.13lb"),
            (1e14 + 0.125, "100000000000000.13lb"),
            (-1e14 - 0.625, "-100000000000000.63lb"),
            (100.0, "100lb"),
            (102.5, "102.5lb"),
            (-0.001, "0lb"),
        ];
        for (value, expected) in cases {
            assert_eq!(shown(quantity(value, Pounds)), expected, "{value}");
        }
    }

    #[test]
    fn an_amount_too_large_to_write_is_none() {
        for value in [1e15, -1e15, f64::INFINITY, f64::NAN] {
            assert_eq!(quantity(value, Pounds).written(), None, "{value}");
        }
    }

    #[test]
    fn a_percentage_needs_a_one_rep_max_and_a_loadable_weight_an_increment() {
        let bare = Lift {
            unit: Kilograms,
            one_rep_max: None,
            rounding: None,
        };
        assert_eq!(bare.weight(quantity(80.0, Percent)), None);
        assert_eq!(
            bare.weight(quantity(80.0, Pounds)),
            Some(quantity(80.0, Pounds))
        );
        assert_eq!(
            bare.loadable(quantity(81.0, Pounds)),
            quantity(81.0, Pounds)
        );
        let lift = Lift {
            one_rep_max: Some(quantity(200.0, Kilograms)),
            rounding: Some(2.5),
            ..bare
        };
        assert_eq!(
            lift.weight(quantity(80.0, Percent)).map(shown),
            Some("160kg".to_owned())
        );
        assert_eq!(shown(lift.loadable(quantity(61.25, Kilograms))), "62.5kg");
        assert_eq!(shown(lift.loadable(quantity(101.0, Pounds))), "45kg");
    }
}
