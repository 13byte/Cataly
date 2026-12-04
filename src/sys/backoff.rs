//! Capped exponential retry delays. Callers decide when to wait, stop, and reset.

use std::time::Duration;

/// Progress through one retry sequence, independent of its clock and cancellation.
pub(crate) struct Backoff {
    initial: Duration,
    maximum: Duration,
    delay: Duration,
}

impl Backoff {
    pub(crate) const fn new(initial: Duration, maximum: Duration) -> Self {
        let initial = cap(initial, maximum);
        Self {
            initial,
            maximum,
            delay: initial,
        }
    }

    /// Looks at the next delay without advancing the sequence.
    pub(crate) const fn delay(&self) -> Duration {
        self.delay
    }

    /// Takes the next delay and doubles it for the following retry, up to the maximum.
    pub(crate) const fn next_delay(&mut self) -> Duration {
        let delay = self.delay;
        self.delay = cap(delay.saturating_mul(2), self.maximum);
        delay
    }

    /// Looks up a delay by the number of retries already used, starting from the initial delay.
    pub(crate) fn delay_at(&self, retries: u32) -> Duration {
        let mut backoff = Self::new(self.initial, self.maximum);
        for _ in 0..retries {
            if backoff.next_delay() == backoff.delay() {
                break;
            }
        }
        backoff.delay()
    }

    pub(crate) const fn reset(&mut self) {
        self.delay = self.initial;
    }

    /// Restarts the sequence if the previous run lasted at least `period`.
    pub(crate) fn reset_after(&mut self, elapsed: Duration, period: Duration) {
        if elapsed >= period {
            self.reset();
        }
    }
}

const fn cap(delay: Duration, maximum: Duration) -> Duration {
    if delay.as_nanos() > maximum.as_nanos() {
        maximum
    } else {
        delay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_double_and_stop_at_the_configured_cap() {
        for (initial, maximum, expected) in [
            (1, 30, [1, 2, 4, 8, 16, 30, 30]),
            (3, 10, [3, 6, 10, 10, 10, 10, 10]),
        ] {
            let mut backoff =
                Backoff::new(Duration::from_secs(initial), Duration::from_secs(maximum));
            assert_eq!(expected.map(|_| backoff.next_delay().as_secs()), expected);
            assert_eq!(backoff.delay_at(1), Duration::from_secs(initial * 2));
            assert_eq!(backoff.delay_at(100), Duration::from_secs(maximum));
        }
    }

    #[test]
    fn only_a_run_at_least_as_long_as_the_reset_period_restarts_the_sequence() {
        let mut backoff = Backoff::new(Duration::from_secs(2), Duration::from_secs(30));
        let reset_period = Duration::from_secs(45);
        assert_eq!(backoff.next_delay(), Duration::from_secs(2));
        backoff.reset_after(
            reset_period.checked_sub(Duration::from_millis(1)).unwrap(),
            reset_period,
        );
        assert_eq!(backoff.next_delay(), Duration::from_secs(4));
        backoff.reset_after(reset_period, reset_period);
        assert_eq!(backoff.next_delay(), Duration::from_secs(2));
        assert_eq!(backoff.next_delay(), Duration::from_secs(4));
    }
}
