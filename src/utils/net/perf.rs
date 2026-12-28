use std::cell::RefCell;
use std::collections::VecDeque;

const MAX_SAMPLES: usize = 200;

thread_local! {
    static HEADER_LATENCIES: RefCell<VecDeque<f64>> = const { RefCell::new(VecDeque::new()) };
}

/// One sample per HTTP attempt that reached response headers, regardless of body outcome.
pub fn record_header_latency(duration_ms: f64) {
    HEADER_LATENCIES.with_borrow_mut(|samples| {
        if samples.len() == MAX_SAMPLES {
            samples.pop_front();
        }
        samples.push_back(duration_ms);
    });
}

pub fn header_latency() -> (Option<f64>, usize) {
    HEADER_LATENCIES.with_borrow(|samples| {
        let count = samples.len();
        let average = (count != 0).then(|| samples.iter().sum::<f64>() / count as f64);
        (average, count)
    })
}

#[cfg(test)]
#[test]
fn rolling_header_latency_includes_zero_and_caps_the_count() {
    assert_eq!(header_latency(), (None, 0));
    record_header_latency(0.0);
    assert_eq!(header_latency(), (Some(0.0), 1));
    for _ in 0..MAX_SAMPLES {
        record_header_latency(12.0);
    }
    assert_eq!(header_latency(), (Some(12.0), MAX_SAMPLES));
}
