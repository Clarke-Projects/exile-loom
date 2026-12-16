//! Weighted choice primitives. No PoE currency or corruption probabilities are asserted here.

pub mod workbench;
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeightError {
    Missing,
    Empty,
    Overflow,
    TicketOutOfRange,
}

/// A reviewed profile must supply every relative weight. A zero is explicit ineligibility;
/// an unknown weight invalidates the entire distribution instead of being treated as zero.
pub fn total(weights: &[Option<u64>]) -> Result<u64, WeightError> {
    let n = weights.iter().try_fold(0_u64, |sum, weight| {
        sum.checked_add(weight.ok_or(WeightError::Missing)?)
            .ok_or(WeightError::Overflow)
    })?;
    if n == 0 {
        Err(WeightError::Empty)
    } else {
        Ok(n)
    }
}

/// Resolve a ticket in zero-based half-open intervals. Caller provides an unbiased
/// ticket in [0,total); this function does not invent an RNG or a game weight.
pub fn ticket_index(weights: &[Option<u64>], mut ticket: u64) -> Result<usize, WeightError> {
    let n = total(weights)?;
    if ticket >= n {
        return Err(WeightError::TicketOutOfRange);
    }
    for (index, weight) in weights.iter().enumerate() {
        let w = weight.ok_or(WeightError::Missing)?;
        if ticket < w {
            return Ok(index);
        }
        ticket -= w;
    }
    Err(WeightError::TicketOutOfRange)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_weights_and_zero_ineligibility() {
        let weights = [Some(2), Some(0), Some(3)];
        assert_eq!(total(&weights), Ok(5));
        assert_eq!(
            (0..5)
                .map(|t| ticket_index(&weights, t).unwrap())
                .collect::<Vec<_>>(),
            [0, 0, 2, 2, 2]
        );
        assert_eq!(
            ticket_index(&weights, 5),
            Err(WeightError::TicketOutOfRange)
        );
    }
    #[test]
    fn unknown_never_acts_like_zero() {
        assert_eq!(
            ticket_index(&[Some(100), None], 0),
            Err(WeightError::Missing)
        );
        assert_eq!(total(&[Some(0)]), Err(WeightError::Empty));
        assert_eq!(
            total(&[Some(u64::MAX), Some(1)]),
            Err(WeightError::Overflow)
        );
    }
}
