//! Shared arithmetic for already identified hit components and flat Mana.
//! Entity, action, scope and data provenance belong to the caller, not the math.

pub(crate) struct Component {
    /// Share of the unscaled hit, including any verified same-type gain.
    pub share: f64,
    pub increased_multiplier: f64,
    pub more: f64,
    pub maximum_only: f64,
}

impl Component {
    pub fn hit(self, [min, max]: [f64; 2]) -> [f64; 2] {
        let factor = self.share.max(0.) * self.increased_multiplier.max(0.) * self.more;
        [
            rounded(min * factor),
            rounded(max * factor * self.maximum_only),
        ]
    }
}

fn rounded(n: f64) -> f64 {
    (n + 8. * f64::EPSILON * n.abs().max(1.)).round()
}

/// The pinned flat-Mana pipeline, not a percent or per-time cost.
pub(crate) fn flat_mana(base: f64, support_multiplier: f64, less: f64, efficiency: f64) -> f64 {
    let factor = (support_multiplier * 10_000. + 1e-8).floor() / 10_000.;
    let after_support = (base * factor + 1e-10).floor();
    let paid = (after_support * less - 1e-10).ceil();
    (paid / (1. + efficiency / 100.)).round().max(0.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gains_use_unscaled_base_and_high_only_does_not_scale_other_components() {
        let base = [50., 70.];
        let physical = Component {
            share: 1.15,
            increased_multiplier: 1.60,
            more: 1.5,
            maximum_only: 1.30,
        }
        .hit(base);
        let cold = Component {
            share: 0.25,
            increased_multiplier: 1.40,
            more: 1.5,
            maximum_only: 1.,
        }
        .hit(base);
        assert_eq!(physical, [138., 251.]);
        assert_eq!(cold, [26., 37.]);
    }

    #[test]
    fn flat_mana_rounds_each_stage_in_order() {
        assert_eq!(flat_mana(203., 1.20 * 1.15, 0.5, 82.), 77.);
        assert_eq!(flat_mana(18., 1.20, 1., 0.), 21.);
        assert_eq!(flat_mana(0., 1.20, 1., 0.), 0.);
    }
}
